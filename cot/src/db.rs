//! Database support along with migration engine and ORM.
//!
//! This module contains the database connection structure, the model trait, and
//! the error types that can occur when interacting with the database.

mod fields;
#[cfg(feature = "mysql")]
pub mod impl_mysql;
#[cfg(feature = "postgres")]
pub mod impl_postgres;
#[cfg(feature = "sqlite")]
pub mod impl_sqlite;
pub mod migrations;
pub mod query;
mod relations;
mod sea_query_db;

use std::fmt::{Display, Formatter};
use std::hash::Hash;
use std::str::FromStr;
use std::sync::Arc;

pub use async_trait::async_trait;
use cot_core::error::impl_into_cot_error;
/// Implement the [`Model`] trait for a struct.
///
/// This macro will generate an implementation of the [`Model`] trait for the
/// given named struct. Note that all the fields of the struct **must**
/// implement the [`DatabaseField`] trait.
///
/// # Model Attributes
/// Cot provides a number of attributes that can be used on a struct to specify
/// how it should be treated by the migration engine and other parts of Cot.
/// These attributes are specified using the `#[model(...)]` attribute on the
/// struct.
///
/// ## `model_type`
/// The model type can be specified using the `model_type` parameter. The model
/// type can be one of the following:
///
/// * `application` (default): The model represents an actual table in a
///   normally running instance of the application.
/// ```
/// use cot::db::{Auto, model};
///
/// #[model(model_type = "application")]
/// // This is equivalent to:
/// // #[model]
/// struct User {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     username: String,
/// }
/// ```
/// * `migration`: The model represents a table that is used for migrations. The
///   model name must be prefixed with an underscore. You shouldn't ever need to
///   use this type; the migration engine will generate the migration model
///   types for you.
///
///   Migration models have two major uses. First, they ensure that the
///   migration engine knows what state the model was in at the time the last
///   migration was generated. This allows the engine to automatically detect
///   the changes and generate the necessary migration code. Second, they allow
///   custom code in migrations: you might want the migration to fill in some
///   data, for example. After the migration has been created, though, the model
///   might have changed. If you tried to use the application model in the
///   migration code (which always represents the latest state of the model), it
///   might not match the actual database schema at the time the migration is
///   applied. You can use the migration model to ensure that your custom code
///   operates exactly on the schema that is present at the time the migration
///   is applied.
///
/// ```
/// // In a migration file
/// use cot::db::{Auto, model};
///
/// #[model(model_type = "migration")]
/// struct _User {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     username: String,
/// }
/// ```
/// * `internal`: The model represents a table that is used internally by Cot
///   (e.g. the `cot__migrations` table, storing which migrations have been
///   applied). They are ignored by the migration generator and should never be
///   used outside Cot code.
/// ```
/// use cot::db::{Auto, model};
///
/// #[model(model_type = "internal")]
/// struct CotMigrations {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     app: String,
///     name: String,
/// }
/// ```
///
/// ## `table_name`
/// By default, the table name is the same as the struct name, converted to
/// snake case. You can specify a custom table name using the `table_name`
/// parameter:
///
/// ```
/// use cot::db::{Auto, model};
///
/// #[model(table_name = "users")]
/// struct User {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     username: String,
/// }
/// ```
///
/// # Field Attributes
/// In addition to the struct-level attributes, you can also specify field-level
/// attributes using the `#[model(...)]` attribute, which is used to specify
/// field-level constraints and properties.
///
/// ## `primary_key`
/// The `primary_key` attribute is used to specify that a field is the primary
/// key of the model. This attribute is required and must be used on exactly one
/// field of the struct.
///
/// ```
/// use cot::db::{Auto, model};
///
/// #[model]
/// struct User {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     username: String,
/// }
/// ```
///
/// ## `unique`
/// The `unique` attribute is used to specify that a field must be unique across
/// all rows in the database. This will create a unique constraint on the
/// corresponding column in the database.
///
/// ```
/// use cot::db::{Auto, model};
///
/// #[model]
/// struct User {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     #[model(unique)]
///     username: String,
/// }
/// ```
///
/// ## `field_name`
/// The `field_name` attribute is used to provide a specific name for the field
/// in the created database table to which the Rust field is mapped to. This
/// allows, in the following example, to map the `name` parameter to the
/// `username` column in the database.
///
/// ```
/// use cot::db::{Auto, model};
///
/// #[model]
/// struct User {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     #[model(field_name = "username")]
///     name: String,
/// }
/// ```
///
/// ## `foreign_key`
///
/// The `foreign_key` attribute configures the referential integrity behavior
/// of a [`ForeignKey`] field. It accepts two optional parameters:
///
/// * `on_delete` — behavior when the referenced row is deleted. Defaults to
///   `"restrict"`.
/// * `on_update` — behavior when the referenced row is updated. Defaults to
///   `"cascade"`.
///
/// > **Note:** The `foreign_key` attribute is only valid on [`ForeignKey`]
/// > fields. Using it
/// > on any other field type will result in a compile error.
///
///
/// ### Basic Usage
///
/// ```
/// use cot::db::{Auto, ForeignKey, model};
///
/// #[model]
/// struct User {
///     #[model(primary_key)]
///     id: Auto<i32>,
/// }
///
/// #[model]
/// struct Post {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     #[model(foreign_key(on_delete = "cascade", on_update = "cascade"))]
///     user_id: ForeignKey<User>,
/// }
/// ```
///
/// ### Supported Policies
///
/// Both `on_delete` and `on_update` accept the following values:
///
/// * `cascade`: Automatically propagates the delete or update to all
///   referencing rows.
///
/// * `restrict`: Prevents the delete or update of a referenced row if any
///   referencing rows exist.
///
/// * `no_action`: Similar to `restrict`, but the referential integrity check is
///   deferred until the end of the transaction, depending on the database.
///
/// * `set_none`: Sets the foreign key column to `NULL` when the referenced row
///   is deleted or updated. Requires the field to be of type
///   `Option<ForeignKey<T>>`.
///
/// ### Examples
///
/// **Cascade deletes, restrict updates** — deleting a `User` cascades to all
/// their `Post`s, but updating a `User`'s primary key is prevented if posts
/// exist:
///
/// ```
/// use cot::db::{Auto, ForeignKey, model};
///
/// # #[model]
/// # struct User {
/// #    #[model(primary_key)]
/// #    id: Auto<i32>,
/// # }
///
/// #[model]
/// struct Post {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     #[model(foreign_key(on_delete = "cascade", on_update = "restrict"))]
///     user_id: ForeignKey<User>,
/// }
/// ```
///
/// **Set none on delete** — when a `User` is deleted, `author_id` is set to
/// `NULL` rather than deleting the `Post`. Note the required `Option` wrapper:
///
/// ```
/// use cot::db::{Auto, ForeignKey, model};
/// # #[model]
/// # struct User {
/// #    #[model(primary_key)]
/// #    id: Auto<i32>,
/// # }
/// #[model]
/// struct Post {
///     #[model(primary_key)]
///     id: Auto<i32>,
///     #[model(foreign_key(on_delete = "set_none", on_update = "no_action"))]
///     author_id: Option<ForeignKey<User>>,
/// }
/// ```
pub use cot_macros::model;
/// A convenient macro that allows you to write queries in a declarative
/// fashion.
///
/// `query!` parses a query expression and lowers it into a
/// [`Query`] builder. The resulting query is still lazy:
/// it is only executed when you call a terminal query method such as
/// [`Query::get`](cot::db::query::Query::get) or
/// [`Query::all`](cot::db::query::Query::all).
///
/// The macro expands roughly to:
///
/// ```ignore
/// <Model as cot::db::Model>::objects().filter(...)
/// ```
///
/// # Query syntax
///
/// Query expressions can reference model fields with `$field_name`, combine
/// conditions with boolean operators, and use comparison and arithmetic
/// operators.
///
/// ```
/// use cot::db::{Database, model, query};
///
/// #[model]
/// #[derive(Debug, Clone)]
/// struct Customer {
///     #[model(primary_key)]
///     id: i32,
///     full_name: String,
///     status: String,
///     price: i32,
///     stock: i32,
///     quantity: i32,
///     is_active: bool
/// }
///
/// # async fn run(db: Database) -> cot::Result<()> {
/// let customer = query!(Customer, $id == 5).get(&db).await?;
/// println!("Customer: {:?}", customer);
/// # Ok(())
/// # }
/// ```
///
/// In the example above, `$id` and `$full_name` refer to fields on the
/// `Customer` model.
///
///
/// ## Field references
///
/// Use `$name` to refer to a model field.
///
/// ```
/// use cot::db::{model, query};
///
/// # #[model]
/// # struct Customer {
/// #     #[model(primary_key)]
/// #     id: i32,
/// #     full_name: String,
/// # }
/// let _ = query!(Customer, $id == 5);
/// ```
///
/// ## Literal values
///
/// Rust literals can be used directly in expressions.
///
/// ```
/// use cot::db::{model, query};
///
/// # #[model]
/// # struct Customer {
/// #     #[model(primary_key)]
/// #     id: i32,
/// #     full_name: String,
/// #     is_active: bool,
/// # }
/// let _ = query!(Customer, $id == 5);
/// let _ = query!(Customer, $full_name == "Jon Doe");
/// let _ = query!(Customer, $is_active == true);
/// ```
///
/// ## Comparison operators
///
/// ```
/// use cot::db::{model, query};
///
/// # #[model]
/// # struct Customer {
/// #     #[model(primary_key)]
/// #     id: i32,
/// # }
/// let _ = query!(Customer, $id == 5);
/// let _ = query!(Customer, $id != 5);
/// let _ = query!(Customer, $id < 10);
/// let _ = query!(Customer, $id <= 10);
/// let _ = query!(Customer, $id > 5);
/// let _ = query!(Customer, $id >= 5);
/// ```
///
/// ## Arithmetic operators
///
/// Query expressions also support arithmetic over fields and values.
///
/// ```
/// use cot::db::{model, query};
///
/// # #[model]
/// # struct Customer {
/// #     #[model(primary_key)]
/// #     id: i32,
/// #     price: i32,
/// #     stock: i32,
/// #     quantity: i32,
/// # }
/// let _ = query!(Customer, $price + 10 > 20);
/// let _ = query!(Customer, $stock - 1 == 20);
/// let _ = query!(Customer, $quantity * 2 < 100);
/// let _ = query!(Customer, $price / 2 != $quantity);
/// ```
///
/// ## Rust-side value expressions
///
/// When an expression does not reference a database field, `query!` can treat
/// it as a Rust value expression. This includes member access, path access, and
/// function calls.
///
/// ```
/// use cot::db::{model, query};
///
/// # #[model]
/// # struct Customer {
/// #     #[model(primary_key)]
/// #     id: i32,
/// #     status: String,
/// # }
/// struct User {
///     id: i32,
/// }
///
/// mod constants {
///     pub const ACTIVE_STATUS: &str = "active";
/// }
///
/// fn next_customer_id() -> i32 {
///     42
/// }
///
/// let user = User { id: 5 };
///
/// let _ = query!(Customer, $id == user.id);
/// let _ = query!(Customer, $status == constants::ACTIVE_STATUS);
/// let _ = query!(Customer, $id == next_customer_id());
/// ```
///
/// ## String pattern matching
///
/// Query expressions support substring, prefix, suffix, and raw
/// glob-pattern matching on `String` fields, via
/// [`contains`](cot::db::query::expr::Expr::contains),
/// [`starts_with`](cot::db::query::expr::Expr::starts_with),
/// [`ends_with`](cot::db::query::expr::Expr::ends_with), and
/// [`raw_like`](cot::db::query::expr::Expr::raw_like), along with an
/// `i`-prefixed case-insensitive counterpart of each
/// ([`icontains`](cot::db::query::expr::Expr::icontains),
/// [`istarts_with`](cot::db::query::expr::Expr::istarts_with),
/// [`iends_with`](cot::db::query::expr::Expr::iends_with),
/// [`iraw_like`](cot::db::query::expr::Expr::iraw_like)).
///
/// ```
/// use cot::db::{model, query};
///
/// # #[model]
/// # struct Customer {
/// #     #[model(primary_key)]
/// #     id: i32,
/// #     full_name: String,
/// # }
/// let _ = query!(Customer, $full_name.contains("Doe"));
/// let _ = query!(Customer, $full_name.icontains("doe"));
/// let _ = query!(Customer, $full_name.starts_with("Jon"));
/// let _ = query!(Customer, $full_name.istarts_with("jon"));
/// let _ = query!(Customer, $full_name.ends_with("Doe"));
/// let _ = query!(Customer, $full_name.iends_with("doe"));
/// ```
///
/// `raw_like`/`iraw_like` accept a raw glob pattern (`*` for zero-or-more
/// characters, `?` for exactly one, `\` to escape a wildcard) rather than
/// a plain literal, for shapes the other four methods can't express, such
/// as a fixed-width or middle-of-string match:
///
/// ```
/// use cot::db::{model, query};
///
/// # #[model]
/// # struct Customer {
/// #     #[model(primary_key)]
/// #     id: i32,
/// #     full_name: String,
/// # }
/// let _ = query!(Customer, $full_name.raw_like("J?n Do*"));
/// let _ = query!(Customer, $full_name.iraw_like("j*n ??e"));
/// ```
///
/// These methods can be combined with boolean and comparison operators
/// like any other expression:
///
/// ```
/// use cot::db::{model, query};
///
/// # #[model]
/// # struct Customer {
/// #     #[model(primary_key)]
/// #     id: i32,
/// #     full_name: String,
/// #     is_active: bool,
/// # }
/// let _ = query!(Customer, $full_name.contains("Doe") && $is_active == true);
/// ```
///
/// See [`Expr::contains`](cot::db::query::expr::Expr::contains) and
/// [`Expr::raw_like`](cot::db::query::expr::Expr::raw_like) for the full
/// semantics, escaping rules, and glob pattern syntax.
pub use cot_macros::query;
use derive_more::{Debug, Deref, Display};
#[cfg(test)]
use mockall::automock;
use query::Query;
use query::expr::SqlQueryBuilder;
use query::expr::like::{CaseSensitivity, LikeExprBuilder};
pub use relations::{ForeignKey, ForeignKeyOnDeletePolicy, ForeignKeyOnUpdatePolicy};
use sea_query::{
    ColumnRef, ExprTrait, Iden, IntoColumnRef, OnConflict, ReturningClause, SchemaStatementBuilder,
    SimpleExpr,
};
use sea_query_sqlx::{SqlxBinder, SqlxValues};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sqlx::{Acquire, Type, TypeInfo};
use thiserror::Error;
use tracing::{Instrument, Level, span, trace};

#[cfg(feature = "mysql")]
use crate::db::impl_mysql::{DatabaseMySql, MySqlRow, MySqlValueRef, TransactionMySql};
#[cfg(feature = "postgres")]
use crate::db::impl_postgres::{
    DatabasePostgres, PostgresRow, PostgresValueRef, TransactionPostgres,
};
#[cfg(feature = "sqlite")]
use crate::db::impl_sqlite::{DatabaseSqlite, SqliteRow, SqliteValueRef, TransactionSqlite};
use crate::db::migrations::ColumnTypeMapper;
use crate::db::query::QueryBuildingError;

const ERROR_PREFIX: &str = "database error:";
/// An error that can occur when interacting with the database.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum DatabaseError {
    /// Database engine error.
    #[error("{ERROR_PREFIX} database engine error: {0}")]
    DatabaseEngineError(#[from] sqlx::Error),
    /// Error when building query.
    #[error("{ERROR_PREFIX} error when building query: {0}")]
    QueryBuildingError(#[from] QueryBuildingError),
    /// Type mismatch in database value.
    #[error(
        "{ERROR_PREFIX} type mismatch in database value: expected `{expected}`, found `{found}`. \
        Perhaps a migration is needed"
    )]
    TypeMismatch {
        /// The expected type.
        expected: String,
        /// The type that was found.
        found: String,
    },
    /// Error when decoding database value.
    #[error("{ERROR_PREFIX} error when decoding database value: {0}")]
    ValueDecode(Box<dyn std::error::Error + 'static + Send + Sync>),
    /// Error when applying migrations.
    #[error("{ERROR_PREFIX} error when applying migrations: {0}")]
    MigrationError(#[from] migrations::MigrationEngineError),
    /// A record could not be found in the database.
    #[error("{ERROR_PREFIX} record with primary key `{primary_key}` not found in the database")]
    RecordNotFound {
        /// The primary key of the record that was not found.
        primary_key: DbValue,
    },
    /// Foreign Key could not be retrieved from the database because the record
    /// was not found.
    #[error("{ERROR_PREFIX} error retrieving a Foreign Key from the database: record not found")]
    ForeignKeyNotFound,
    /// Error when a foreign key constraint is violated in the database.
    #[error("{ERROR_PREFIX} foreign key constraint violation")]
    ForeignKeyViolation,
    /// Error when a unique constraint is violated in the database.
    #[error("{ERROR_PREFIX} unique constraint violation")]
    UniqueViolation,
    /// Single model has more fields than database parameter limit.
    #[error(
        "{ERROR_PREFIX} model has {field_count} fields which exceeds the database parameter limit \
        of {limit}"
    )]
    BulkInsertModelTooLarge {
        /// The number of fields in the model.
        field_count: usize,
        /// The database parameter limit.
        limit: usize,
    },
    /// Attempted bulk create with a model that only contains Auto fields.
    #[error(
        "{ERROR_PREFIX} bulk_insert requires at least one non-auto field. Models with only \
        auto-generated fields should be created individually using insert()"
    )]
    BulkInsertNoValueColumns,
    /// Data returned by the bulk insert does not match the expected number of
    /// rows.
    #[error(
        "{ERROR_PREFIX} bulk insert: expected {expected} rows, but got {actual}. This may be \
        due to concurrent inserts or gaps in auto-increment IDs if using MySQL backend, or \
        might be a general database misbehavior otherwise."
    )]
    BulkInsertReturnDataInvalid {
        /// The expected number of rows.
        expected: usize,
        /// The actual number of rows returned.
        actual: usize,
    },
}
impl_into_cot_error!(DatabaseError, INTERNAL_SERVER_ERROR);

impl DatabaseError {
    /// Creates a new database error from a value decode error.
    #[must_use]
    pub fn value_decode(error: impl std::error::Error + 'static + Send + Sync) -> Self {
        Self::ValueDecode(Box::new(error))
    }
}

/// An alias for [`Result`] that uses [`DatabaseError`] as the error type.
pub type Result<T> = std::result::Result<T, DatabaseError>;

#[expect(missing_docs)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum ModelType {
    Application,
    Migration,
    Internal,
}

/// A model trait for database models.
///
/// This trait is used to define a model that can be stored in a database.
/// It is used to define the structure of the model, the table name, and the
/// columns.
///
/// # Deriving
///
/// This trait can, and should be derived using the [`model`] attribute macro.
/// This macro generates the implementation of the trait for the type, including
/// the implementation of the `Fields` helper struct.
///
/// ```
/// use cot::db::model;
///
/// #[model]
/// struct MyModel {
///     #[model(primary_key)]
///     id: i32,
///     name: String,
/// }
/// ```
#[async_trait]
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not marked as a database model",
    label = "`{Self}` is not annotated with `#[cot::db::model]`",
    note = "annotate `{Self}` with the `#[cot::db::model]` attribute"
)]
pub trait Model: Sized + Send + 'static {
    #[allow(
        clippy::allow_attributes,
        clippy::doc_markdown,
        reason = "UPPER_SNAKE_CASE"
    )]
    /// A helper structure for the fields of the model.
    ///
    /// This structure should a constant [`FieldRef`](query::FieldRef) instance
    /// for each field in the model. Note that the names of the fields
    /// should be written in UPPER_SNAKE_CASE, just like other constants in
    /// Rust.
    type Fields;

    /// The primary key type of the model.
    type PrimaryKey: PrimaryKey;

    /// The name of the app in which this model is defined.
    const APP_NAME: &'static str;

    /// The name of the table in the database.
    const TABLE_NAME: Identifier;

    /// The name of the primary key column in the database.
    const PRIMARY_KEY_NAME: Identifier;

    /// The columns of the model.
    const COLUMNS: &'static [Column];

    #[expect(missing_docs)]
    const MODEL_TYPE: ModelType = ModelType::Application;

    /// Creates a model instance from a database row.
    ///
    /// # Errors
    ///
    /// This method can return an error if the data in the row is not compatible
    /// with the model.
    fn from_db(db_row: Row) -> Result<Self>;

    /// Updates the model instance from a database row.
    ///
    /// This is used by the ORM to update the model instance after saving with
    /// the data for the [`Auto`] fields.
    ///
    /// # Errors
    ///
    /// This method can return an error if the data in the row is not compatible
    /// with the model.
    fn update_from_db(&mut self, db_row: Row, columns: &[usize]) -> Result<()>;

    /// Returns the primary key of the model.
    fn primary_key(&self) -> &Self::PrimaryKey;

    /// Used by the ORM to set the primary key of the model after it has been
    /// saved to the database.
    fn set_primary_key(&mut self, primary_key: Self::PrimaryKey);

    /// Gets the values of the model for the given columns.
    fn get_values(&self, columns: &[usize]) -> Vec<&dyn ToDbFieldValue>;

    /// Returns a query for all objects of this model.
    #[must_use]
    fn objects() -> Query<Self> {
        Query::new()
    }

    /// Queries the database for a model instance with the given primary key.
    ///
    /// # Errors
    ///
    /// This method can return an error if the model instance could not be
    /// found in the database, or there was a problem with the database
    /// connection.
    async fn get_by_primary_key<DB: DatabaseBackend>(
        db: DB,
        pk: Self::PrimaryKey,
    ) -> Result<Option<Self>>;

    /// Inserts the model instance to the database, or updates an instance
    /// with the same primary key if it already exists.
    ///
    /// To force insert or force update, use the [`Self::insert`] or
    /// [`Self::update`] methods instead.
    ///
    /// Any field still set to [`Auto::Auto`] (typically an auto-incrementing
    /// primary key) will be populated with the value assigned by the
    /// database, becoming [`Auto::Fixed`] once this method returns
    /// successfully.
    ///
    /// # Errors
    ///
    /// This method can return an error if the model instance could not be
    /// inserted into the database, for instance because the migrations
    /// haven't been applied, or there was a problem with the database
    /// connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Model, model};
    /// # use cot::db::migrations::{Field, Operation};
    /// # use cot::db::{Database, Identifier, DatabaseField};
    /// # use cot::Result;
    ///
    /// #[model]
    /// struct MyModel {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<()> {
    /// # const OPERATION: Operation = Operation::create_model()
    /// #     .table_name(Identifier::new("cot__my_model"))
    /// #     .fields(&[
    /// #         Field::new(Identifier::new("id"), <i32 as DatabaseField>::TYPE)
    /// #             .primary_key()
    /// #             .auto(),
    /// #     ])
    /// #     .build();
    ///
    /// let database = Database::new("sqlite::memory:").await?;
    /// # OPERATION.forwards(&database).await?;
    ///
    /// let mut my_model = MyModel { id: Auto::auto() };
    /// my_model.save(&database).await?;
    /// assert!(matches!(my_model.id, Auto::Fixed(_)));
    /// # Ok(())
    /// # }
    /// ```
    async fn save<DB: DatabaseBackend>(&mut self, mut db: DB) -> Result<()> {
        db.insert_or_update(self).await?;
        Ok(())
    }

    /// Insert the model instance to the database.
    ///
    /// Any field still set to [`Auto::Auto`] (typically an auto-incrementing
    /// primary key) will be populated with the value assigned by the
    /// database, becoming [`Auto::Fixed`] once this method returns
    /// successfully.
    ///
    /// # Errors
    ///
    /// This method can return an error if the model instance could not be
    /// inserted into the database, for instance because the migrations
    /// haven't been applied, or there was a problem with the database
    /// connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Model, model};
    /// # use cot::db::migrations::{Field, Operation};
    /// # use cot::db::{Database, Identifier, DatabaseField};
    /// # use cot::Result;
    ///
    /// #[model]
    /// struct MyModel {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<()> {
    /// # const OPERATION: Operation = Operation::create_model()
    /// #     .table_name(Identifier::new("cot__my_model"))
    /// #     .fields(&[
    /// #         Field::new(Identifier::new("id"), <i32 as DatabaseField>::TYPE)
    /// #             .primary_key()
    /// #             .auto(),
    /// #     ])
    /// #     .build();
    ///
    /// let database = Database::new("sqlite::memory:").await?;
    /// # OPERATION.forwards(&database).await?;
    ///
    /// let mut my_model = MyModel { id: Auto::auto() };
    /// my_model.insert(&database).await?;
    /// assert!(matches!(my_model.id, Auto::Fixed(_)));
    /// # Ok(())
    /// # }
    /// ```
    async fn insert<DB: DatabaseBackend>(&mut self, mut db: DB) -> Result<()> {
        db.insert(self).await?;
        Ok(())
    }

    /// Update the model instance in the database.
    ///
    /// Unlike [`Self::save`] and [`Self::insert`], this method does not
    /// populate [`Auto`] fields: every field, including the primary key,
    /// must already be [`Auto::Fixed`] before calling this method.
    ///
    /// # Errors
    ///
    /// This method can return an error if the model instance could not be
    /// inserted into the database, for instance because the migrations
    /// haven't been applied, or there was a problem with the database
    /// connection.
    ///
    /// This method can return an error if the model with the given primary key
    /// could not be found in the database.
    ///
    /// # Panics
    ///
    /// This method will panic if any field is still set to [`Auto::Auto`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Model, model};
    /// # use cot::db::migrations::{Field, Operation};
    /// # use cot::db::{Database, Identifier, DatabaseField};
    /// # use cot::Result;
    ///
    /// #[model]
    /// struct MyModel {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    ///     name: String,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<()> {
    /// # const OPERATION: Operation = Operation::create_model()
    /// #     .table_name(Identifier::new("cot__my_model"))
    /// #     .fields(&[
    /// #         Field::new(Identifier::new("id"), <i32 as DatabaseField>::TYPE)
    /// #             .primary_key()
    /// #             .auto(),
    /// #         Field::new(Identifier::new("name"), <String as DatabaseField>::TYPE),
    /// #     ])
    /// #     .build();
    ///
    /// let database = Database::new("sqlite::memory:").await?;
    /// # OPERATION.forwards(&database).await?;
    ///
    /// let mut my_model = MyModel {
    ///     id: Auto::auto(),
    ///     name: "first".to_string(),
    /// };
    /// // The primary key must already be `Auto::Fixed` before calling `update`,
    /// // so insert the row first.
    /// my_model.insert(&database).await?;
    ///
    /// my_model.name = "second".to_string();
    /// my_model.update(&database).await?;
    /// assert_eq!(my_model.name, "second");
    /// # Ok(())
    /// # }
    /// ```
    async fn update<DB: DatabaseBackend>(&mut self, mut db: DB) -> Result<()> {
        db.update(self).await?;
        Ok(())
    }

    /// Bulk insert multiple model instances to the database in a single query.
    ///
    /// This method is significantly faster than calling [`Self::insert`]
    /// multiple times, as it combines all instances into a single SQL
    /// `INSERT` statement with multiple value sets.
    ///
    /// # Backend-specific behavior
    ///
    /// ## MySQL
    ///
    /// MySQL does not support returning auto-generated fields in bulk
    /// insert or update operations. Because of this, any fields marked as
    /// [`Auto`] will be populated by running a separate `SELECT` query which
    /// assumes that the auto-generated fields are sequentially assigned.
    /// This might lead to errors if there are concurrent inserts happening,
    /// or if the auto-generated fields are not sequential for other reasons.
    ///
    /// # Errors
    ///
    /// Returns error if:
    /// - Database connection fails
    /// - Unique constraint is violated
    /// - Single model has more fields than the database parameter limit
    /// - Model only contains auto-generated fields
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let mut todos = vec![
    ///     TodoItem { id: Auto::auto(), title: "Task 1".into() },
    ///     TodoItem { id: Auto::auto(), title: "Task 2".into() },
    ///     TodoItem { id: Auto::auto(), title: "Task 3".into() },
    /// ];
    ///
    /// TodoItem::bulk_insert(&db, &mut todos).await?;
    ///
    /// // After insertion, all todos have populated IDs
    /// assert!(todos[0].id.is_fixed());
    /// ```
    async fn bulk_insert<DB: DatabaseBackend>(mut db: DB, instances: &mut [Self]) -> Result<()> {
        db.bulk_insert(instances).await?;
        Ok(())
    }

    /// Bulk insert multiple model instances to the database in a single query,
    /// or updates existing instances with the same primary keys.
    ///
    /// This method is significantly faster than calling
    /// [`Self::insert`]/[`Self::update`] multiple times, as it combines all
    /// instances into a single SQL `INSERT` statement with multiple value
    /// sets.
    ///
    /// # Backend-specific behavior
    ///
    /// See the docs for [`Self::bulk_insert`] for backend-specific behavior.
    ///
    /// # Errors
    ///
    /// Returns error if:
    /// - Database connection fails
    /// - Unique constraint is violated
    /// - Single model has more fields than the database parameter limit
    /// - Model only contains auto-generated fields
    ///
    /// # Examples
    ///
    /// ```ignore
    /// let mut todos = vec![
    ///     TodoItem { id: Auto::auto(), title: "Task 1".into() },
    ///     TodoItem { id: Auto::auto(), title: "Task 2".into() },
    ///     TodoItem { id: Auto::auto(), title: "Task 3".into() },
    /// ];
    ///
    /// TodoItem::bulk_insert_or_update(&db, &mut todos).await?;
    ///
    /// // After insertion, all todos have populated IDs
    /// assert!(todos[0].id.is_fixed());
    /// ```
    async fn bulk_insert_or_update<DB: DatabaseBackend>(
        mut db: DB,
        instances: &mut [Self],
    ) -> Result<()> {
        db.bulk_insert_or_update(instances).await?;
        Ok(())
    }
}

/// An identifier structure that holds table or column name as a string.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Display, Deref)]
pub struct Identifier(&'static str);

impl Identifier {
    /// Creates a new identifier from a static string.
    #[must_use]
    pub const fn new(s: &'static str) -> Self {
        Self(s)
    }

    /// Returns the inner string of the identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0
    }
}

impl From<&'static str> for Identifier {
    fn from(s: &'static str) -> Self {
        Self::new(s)
    }
}

impl Iden for Identifier {
    fn unquoted(&self) -> &str {
        self.as_str()
    }
}
impl Iden for &Identifier {
    fn unquoted(&self) -> &str {
        self.as_str()
    }
}

/// A column structure that holds the name of the column and some additional
/// schema information.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Column {
    name: Identifier,
}

impl Column {
    /// Creates a new column with the given name.
    #[must_use]
    pub const fn new(name: Identifier) -> Self {
        Self { name }
    }
}

/// A marker trait that denotes that a type can be used as a primary key in a
/// database.
pub trait PrimaryKey: DatabaseField + Clone {}

/// A row structure that holds the data of a single row retrieved from the
/// database.
#[non_exhaustive]
#[derive(Debug)]
pub enum Row {
    /// A row from a SQLite database.
    #[cfg(feature = "sqlite")]
    Sqlite(SqliteRow),
    /// A row from a PostgreSQL database.
    #[cfg(feature = "postgres")]
    Postgres(PostgresRow),
    /// A row from a MySQL database.
    #[cfg(feature = "mysql")]
    MySql(MySqlRow),
}

impl Row {
    /// Gets the value at the given index and converts it to the given type.
    /// The index is zero-based.
    ///
    /// # Errors
    ///
    /// This method can return an error if the value at the given index is not
    /// compatible with the Rust type.
    ///
    /// This can also return an error if the index is out of bounds of the row
    /// returned by the database.
    pub fn get<T: FromDbValue>(&self, index: usize) -> Result<T> {
        let result = match self {
            #[cfg(feature = "sqlite")]
            Row::Sqlite(sqlite_row) => sqlite_row
                .get_raw(index)
                .and_then(|value| T::from_sqlite(value))?,
            #[cfg(feature = "postgres")]
            Row::Postgres(postgres_row) => postgres_row
                .get_raw(index)
                .and_then(|value| T::from_postgres(value))?,
            #[cfg(feature = "mysql")]
            Row::MySql(mysql_row) => mysql_row
                .get_raw(index)
                .and_then(|value| T::from_mysql(value))?,
        };

        Ok(result)
    }
}

/// A trait denoting that some type can be used as a field in a database.
pub trait DatabaseField: FromDbValue + ToDbFieldValue {
    /// Whether the field can be `NULL` in the database.
    ///
    /// This is `false` by default, meaning that the field is required in the
    /// database. This is set to `true` for [`Option`] types.
    const NULLABLE: bool = false;

    /// The type of the column in the database as one of the variants of
    /// the [`ColumnType`] enum.
    ///
    /// # Changing the column type after initial implementation
    ///
    /// Note that this should never be changed after the type is implemented.
    /// The migration generator is unable to detect a change in the column type
    /// and will not generate a migration for it. If the column type needs to
    /// be changed, a manual migration should be written, or a new type should
    /// be created.
    ///
    /// This is especially important for types that are stored as fixed-length
    /// strings in the database, as the migration generator cannot detect a
    /// change in the string length. For this reason, it's recommended to use
    /// the [`LimitedString`] type for fixed-length strings (which uses const
    /// generics, so each change in the length will be a new type) instead of
    /// a custom type with a fixed length.
    const TYPE: ColumnType;
}

/// A trait for converting a database value to a Rust value.
pub trait FromDbValue {
    /// Converts the given SQLite database value to a Rust value.
    ///
    /// # Errors
    ///
    /// This method can return an error if the value is not compatible with the
    /// Rust type.
    #[cfg(feature = "sqlite")]
    fn from_sqlite(value: SqliteValueRef<'_>) -> Result<Self>
    where
        Self: Sized;

    /// Converts the given PostgreSQL database value to a Rust value.
    ///
    /// # Errors
    ///
    /// This method can return an error if the value is not compatible with the
    /// Rust type.
    #[cfg(feature = "postgres")]
    fn from_postgres(value: PostgresValueRef<'_>) -> Result<Self>
    where
        Self: Sized;

    /// Converts the given MySQL database value to a Rust value.
    ///
    /// # Errors
    ///
    /// This method can return an error if the value is not compatible with the
    /// Rust type.
    #[cfg(feature = "mysql")]
    fn from_mysql(value: MySqlValueRef<'_>) -> Result<Self>
    where
        Self: Sized;
}

/// An alias for the value type internally used by the [`sea_query`] crate.
pub type DbValue = sea_query::Value;

/// A trait for converting a Rust value to a database value.
pub trait ToDbValue: Send + Sync {
    /// Converts the Rust value to a `sea_query` value.
    ///
    /// This method is used to convert the Rust value to a value that can be
    /// used in a query.
    fn to_db_value(&self) -> DbValue;
}

/// A generalization of [`ToDbValue`] that can also return a marker that means a
/// value should be automatically generated by the database.
pub trait ToDbFieldValue {
    /// Converts the Rust value to a [`DbFieldValue`] that indicates whether
    /// the value should be automatically generated by the database, or
    /// contains a specific, explicitly provided value.
    fn to_db_field_value(&self) -> DbFieldValue;
}

/// Represents a value for a field in the database.
///
/// This enum is used to indicate whether a field's value should be explicitly
/// included in a query or automatically generated by the database.
///
/// - [`DbFieldValue::Auto`]: The field's value will be automatically generated
///   by the database and not included in the query.
/// - [`DbFieldValue::Value`]: A specific value is provided and included in the
///   query.
///
/// # Examples
///
/// Using `DbFieldValue` to represent a field value in an insert operation:
///
/// ```
/// use cot::db::{DbFieldValue, DbValue};
///
/// // Simulate a database field with a specific value
/// let value_field = DbFieldValue::Value(DbValue::Int(Some(42)));
/// assert!(value_field.is_value());
/// assert!(!value_field.is_auto());
///
/// // Simulate a database field with an auto-incremented value
/// let auto_field = DbFieldValue::Auto;
/// assert!(auto_field.is_auto());
/// assert!(!auto_field.is_value());
///
/// // Extract the value from a DbFieldValue::Value variant
/// if let DbFieldValue::Value(val) = value_field {
///     println!("Field value: {:?}", val);
/// }
///
/// // Attempting to unwrap an auto-generated field will panic:
/// // auto_field.unwrap_value(); // This would panic!
/// ```
#[derive(Debug, Clone, PartialEq)]
pub enum DbFieldValue {
    /// The value should be automatically generated by the database and not
    /// included in the query.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{DbFieldValue, DbValue};
    ///
    /// let auto_field = DbFieldValue::Auto;
    /// assert!(auto_field.is_auto());
    /// ```
    Auto,
    /// A value that should be included in the query.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{DbFieldValue, DbValue};
    ///
    /// let value_field = DbFieldValue::Value(DbValue::Int(Some(42)));
    /// assert!(value_field.is_value());
    /// assert_eq!(value_field.unwrap_value(), DbValue::Int(Some(42)));
    /// ```
    Value(DbValue),
}

impl DbFieldValue {
    /// Returns true if the field value is automatically generated by the
    /// database.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::DbFieldValue;
    ///
    /// let auto_field = DbFieldValue::Auto;
    /// assert!(auto_field.is_auto());
    /// ```
    #[must_use]
    pub fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }

    /// Returns true if the field value is explicitly provided and included in
    /// the query.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{DbFieldValue, DbValue};
    ///
    /// let value_field = DbFieldValue::Value(DbValue::Int(Some(42)));
    /// assert!(value_field.is_value());
    /// ```
    #[must_use]
    pub fn is_value(&self) -> bool {
        matches!(self, Self::Value(_))
    }

    /// Returns the value of the field if it is explicitly provided and included
    /// in the query.
    ///
    /// # Panics
    ///
    /// This method will panic if the field value is automatically generated by
    /// the database.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{DbFieldValue, DbValue};
    ///
    /// let value_field = DbFieldValue::Value(DbValue::Int(Some(42)));
    /// assert_eq!(value_field.unwrap_value(), DbValue::Int(Some(42)));
    /// ```
    #[must_use]
    #[track_caller]
    pub fn unwrap_value(self) -> DbValue {
        self.expect_value("called DbValue::unwrap_value() on a wrong DbValue variant")
    }

    /// Returns the value of the field if it is explicitly provided and included
    /// in the query.
    ///
    /// # Panics
    ///
    /// This method will panic with given message if the field value is
    /// automatically generated by the database.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{DbFieldValue, DbValue};
    ///
    /// let value_field = DbFieldValue::Value(DbValue::Int(Some(42)));
    /// assert_eq!(
    ///     value_field.expect_value("expected value"),
    ///     DbValue::Int(Some(42))
    /// );
    /// ```
    #[must_use]
    #[track_caller]
    pub fn expect_value(self, message: &str) -> DbValue {
        match self {
            Self::Value(value) => value,
            Self::Auto => panic!("{message}"),
        }
    }
}

impl<T: ToDbValue> ToDbFieldValue for T {
    fn to_db_field_value(&self) -> DbFieldValue {
        DbFieldValue::Value(self.to_db_value())
    }
}

impl<T: Into<DbValue>> From<T> for DbFieldValue {
    fn from(value: T) -> Self {
        Self::Value(value.into())
    }
}

impl<T: ToDbValue + ?Sized> ToDbValue for &T {
    fn to_db_value(&self) -> DbValue {
        (*self).to_db_value()
    }
}

trait SqlxRowRef {
    type ValueRef<'r>: SqlxValueRef<'r>
    where
        Self: 'r;

    fn get_raw(&self, index: usize) -> Result<Self::ValueRef<'_>>;
}

/// A trait for accessing raw database values from a specific database backend.
/// This provides low-level access to database-specific value references.
pub trait SqlxValueRef<'r>: Sized {
    /// The specific database backend type.
    type DB: sqlx::Database;

    /// Returns the raw database value reference.
    fn get_raw(self) -> <Self::DB as sqlx::Database>::ValueRef<'r>;

    /// Decodes the database value into a Rust value.
    ///
    /// # Errors
    ///
    /// This method can return an error if the database value is not compatible
    /// with the Rust type.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::impl_sqlite::SqliteValueRef;
    /// use cot::db::{FromDbValue, Model, SqlxValueRef};
    ///
    /// # use cot::db::impl_postgres::PostgresValueRef;
    /// # use cot::db::impl_mysql::MySqlValueRef;
    ///
    /// struct MyField(pub String);
    ///
    /// impl FromDbValue for MyField {
    ///     fn from_sqlite(value: SqliteValueRef<'_>) -> cot::db::Result<Self> {
    ///         Ok(MyField(value.get::<String>()?))
    ///     }
    /// #
    /// #    fn from_postgres(value: PostgresValueRef<'_>) -> cot::db::Result<Self> {
    /// #        unimplemented!()
    /// #    }
    /// #
    /// #    fn from_mysql(value: MySqlValueRef<'_>) -> cot::db::Result<Self> {
    /// #        unimplemented!()
    /// #    }
    /// }
    /// ```
    fn get<T: sqlx::decode::Decode<'r, Self::DB> + Type<Self::DB>>(self) -> Result<T> {
        use sqlx::ValueRef;

        let value = self.get_raw();

        if !value.is_null() {
            let ty = value.type_info();

            if !ty.is_null() && !T::compatible(&ty) {
                return Err(DatabaseError::TypeMismatch {
                    expected: T::type_info().to_string(),
                    found: ty.to_string(),
                });
            }
        }
        T::decode(value).map_err(DatabaseError::ValueDecode)
    }
}

/// A database transaction structure that holds a transaction to the database.
#[derive(Debug)]
pub struct Transaction<'a> {
    inner: TransactionImpl<'a>,
    context: DatabaseContext,
}

#[derive(Debug)]
enum TransactionImpl<'a> {
    #[cfg(feature = "sqlite")]
    Sqlite(TransactionSqlite<'a>),
    #[cfg(feature = "postgres")]
    Postgres(TransactionPostgres<'a>),
    #[cfg(feature = "mysql")]
    MySql(TransactionMySql<'a>),
}

impl Transaction<'_> {
    /// Commits the transaction.
    ///
    /// # Errors
    ///
    /// Returns an error if the transaction could not be committed.
    pub async fn commit(self) -> Result<()> {
        match self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(inner) => inner.commit().await,
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(inner) => inner.commit().await,
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(inner) => inner.commit().await,
        }
    }

    /// Rolls back the transaction.
    ///
    /// # Errors
    ///
    /// Returns an error if the transaction could not be rolled back.
    pub async fn rollback(self) -> Result<()> {
        match self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(inner) => inner.rollback().await,
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(inner) => inner.rollback().await,
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(inner) => inner.rollback().await,
        }
    }

    /// Starts a new database transaction (savepoint).
    ///
    /// # Errors
    ///
    /// Returns an error if the transaction could not be started.
    pub async fn begin(&mut self) -> Result<Transaction<'_>> {
        let inner = match &mut self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(inner) => {
                TransactionImpl::Sqlite(TransactionSqlite::new(inner.inner.begin().await?))
            }
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(inner) => {
                TransactionImpl::Postgres(TransactionPostgres::new(inner.inner.begin().await?))
            }
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(inner) => {
                TransactionImpl::MySql(TransactionMySql::new(inner.inner.begin().await?))
            }
        };

        Ok(Transaction {
            inner,
            context: self.context,
        })
    }

    /// Executes a raw SQL query within the transaction.
    ///
    /// This is the transaction-scoped counterpart of [`Database::raw`].
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// Can return an error if the database connection is lost.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Database;
    ///
    /// # #[tokio::main]
    /// # async fn main() -> cot::Result<()> {
    /// let db = Database::new("sqlite::memory:").await?;
    /// let mut transaction = db.begin().await?;
    /// transaction
    ///     .raw("CREATE TABLE test (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT)")
    ///     .await?;
    /// transaction.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn raw(&mut self, query: &str) -> Result<StatementResult> {
        self.raw_with(query, &[]).await
    }

    /// Executes a raw SQL query with parameters within the transaction.
    ///
    /// This is the transaction-scoped counterpart of [`Database::raw_with`].
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// Can return an error if the database connection is lost.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Database;
    ///
    /// # #[tokio::main]
    /// # async fn main() -> cot::Result<()> {
    /// let db = Database::new("sqlite::memory:").await?;
    /// let mut transaction = db.begin().await?;
    /// transaction
    ///     .raw("CREATE TABLE test (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT)")
    ///     .await?;
    /// transaction
    ///     .raw_with("INSERT INTO test (name) VALUES (?)", &[&"cot"])
    ///     .await?;
    /// transaction.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn raw_with(
        &mut self,
        query: &str,
        values: &[&dyn ToDbValue],
    ) -> Result<StatementResult> {
        let values = values
            .iter()
            .map(ToDbValue::to_db_value)
            .collect::<Vec<_>>();
        let values = SqlxValues(sea_query::Values(values));

        let result = match &mut self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(inner) => inner.raw_with(query, values).await?,
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(inner) => inner.raw_with(query, values).await?,
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(inner) => inner.raw_with(query, values).await?,
        };

        Ok(result)
    }

    /// Executes a raw SQL query within the transaction and maps the results to
    /// a model type.
    ///
    /// This is the transaction-scoped counterpart of [`Database::raw_as`].
    ///
    /// # Safety
    ///
    /// This method executes the raw SQL string without any sanitization.
    /// Callers are responsible for ensuring the query is safe.
    ///
    /// # Errors
    ///
    /// Returns an error if the query is invalid, if the model doesn't exist in
    /// the database, or if the database connection is lost.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Database, model};
    ///
    /// #[model]
    /// struct User {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    ///     username: String,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> cot::Result<()> {
    /// let db = Database::new("sqlite::memory:").await?;
    /// let mut transaction = db.begin().await?;
    /// transaction
    ///     .raw("CREATE TABLE user (id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT)")
    ///     .await?;
    /// transaction
    ///     .raw("INSERT INTO user (username) VALUES ('jondoe')")
    ///     .await?;
    ///
    /// let users = transaction.raw_as::<User>("SELECT * FROM user").await?;
    /// assert_eq!(users.len(), 1);
    /// transaction.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn raw_as<T: Model>(&mut self, query: &str) -> Result<Vec<T>> {
        self.raw_as_with(query, &[]).await
    }

    /// Executes a raw SQL query with parameters within the transaction and maps
    /// the results to a model type.
    ///
    /// This is the transaction-scoped counterpart of [`Database::raw_as_with`].
    ///
    /// # Safety
    ///
    /// This method executes the raw SQL string without any sanitization.
    /// Callers are responsible for ensuring the query is safe. The bound
    /// `values`, however, are passed to the database driver separately from
    /// the query text and are safe from SQL injection.
    ///
    /// # Errors
    ///
    /// Returns an error if the query is invalid, if the model doesn't exist in
    /// the database, or if the database connection is lost.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Database, model};
    ///
    /// #[model]
    /// struct User {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    ///     username: String,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> cot::Result<()> {
    /// let db = Database::new("sqlite::memory:").await?;
    /// let mut transaction = db.begin().await?;
    /// transaction
    ///     .raw("CREATE TABLE user (id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT)")
    ///     .await?;
    /// transaction
    ///     .raw("INSERT INTO user (username) VALUES ('jondoe')")
    ///     .await?;
    ///
    /// let users = transaction
    ///     .raw_as_with::<User>("SELECT * FROM user WHERE username = ?", &[&"jondoe"])
    ///     .await?;
    /// assert_eq!(users.len(), 1);
    /// transaction.commit().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn raw_as_with<T: Model>(
        &mut self,
        query: &str,
        values: &[&dyn ToDbValue],
    ) -> Result<Vec<T>> {
        let values = values
            .iter()
            .map(ToDbValue::to_db_value)
            .collect::<Vec<_>>();
        let values = SqlxValues(sea_query::Values(values));

        let rows = self.fetch_all(&RawStatement { sql: query, values }).await?;
        rows.into_iter().map(T::from_db).collect::<Result<_>>()
    }

    async fn fetch_option<T>(&mut self, statement: &T) -> Result<Option<Row>>
    where
        T: SqlxBinder + Send + Sync,
    {
        let result = match &mut self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(inner) => {
                inner.fetch_option::<T>(statement).await?.map(Row::Sqlite)
            }
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(inner) => {
                inner.fetch_option::<T>(statement).await?.map(Row::Postgres)
            }
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(inner) => {
                inner.fetch_option::<T>(statement).await?.map(Row::MySql)
            }
        };

        Ok(result)
    }

    async fn fetch_all<T>(&mut self, statement: &T) -> Result<Vec<Row>>
    where
        T: SqlxBinder + Send + Sync,
    {
        let result = match &mut self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(inner) => inner
                .fetch_all::<T>(statement)
                .await?
                .into_iter()
                .map(Row::Sqlite)
                .collect(),
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(inner) => inner
                .fetch_all::<T>(statement)
                .await?
                .into_iter()
                .map(Row::Postgres)
                .collect(),
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(inner) => inner
                .fetch_all::<T>(statement)
                .await?
                .into_iter()
                .map(Row::MySql)
                .collect(),
        };

        Ok(result)
    }

    async fn execute_statement<T>(&mut self, statement: &T) -> Result<StatementResult>
    where
        T: SqlxBinder + Send + Sync,
    {
        let result = match &mut self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(inner) => inner.execute_statement::<T>(statement).await?,
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(inner) => inner.execute_statement::<T>(statement).await?,
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(inner) => inner.execute_statement::<T>(statement).await?,
        };

        Ok(result)
    }
}

#[async_trait]
impl DatabaseBackend for Transaction<'_> {
    async fn insert_or_update<T: Model>(&mut self, data: &mut T) -> Result<()> {
        Database::insert_or_update_generic(self, data, true).await
    }

    async fn insert<T: Model>(&mut self, data: &mut T) -> Result<()> {
        Database::insert_or_update_generic(self, data, false).await
    }

    async fn update<T: Model>(&mut self, data: &mut T) -> Result<()> {
        Database::update_generic(self, data).await
    }

    async fn bulk_insert<T: Model>(&mut self, data: &mut [T]) -> Result<()> {
        Database::bulk_insert_generic(self, data, false).await
    }

    async fn bulk_insert_or_update<T: Model>(&mut self, data: &mut [T]) -> Result<()> {
        Database::bulk_insert_generic(self, data, true).await
    }

    async fn query<T: Model>(&mut self, query: &Query<T>) -> Result<Vec<T>> {
        Database::query_generic(self, query).await
    }

    async fn get<T: Model>(&mut self, query: &Query<T>) -> Result<Option<T>> {
        Database::get_generic(self, query).await
    }

    async fn exists<T: Model>(&mut self, query: &Query<T>) -> Result<bool> {
        Database::exists_generic(self, query).await
    }

    async fn count<T: Model>(&mut self, query: &Query<T>) -> Result<u64> {
        Database::count_generic(self, query).await
    }

    async fn delete<T: Model>(&mut self, query: &Query<T>) -> Result<StatementResult> {
        Database::delete_generic(self, query).await
    }
}

impl LikeExprBuilder for Transaction<'_> {
    fn like_expr(
        &self,
        lhs: SimpleExpr,
        glob_pattern: &str,
        case_sensitivity: CaseSensitivity,
    ) -> std::result::Result<SimpleExpr, QueryBuildingError> {
        match &self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(_) => {
                impl_sqlite::build_like_expr(lhs, glob_pattern, case_sensitivity)
            }
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(_) => {
                impl_postgres::build_like_expr(lhs, glob_pattern, case_sensitivity)
            }
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(_) => {
                impl_mysql::build_like_expr(lhs, glob_pattern, case_sensitivity)
            }
        }
    }
}

#[async_trait]
trait RawExecutor {
    async fn fetch_option<T>(&mut self, statement: &T) -> Result<Option<Row>>
    where
        T: SqlxBinder + Send + Sync;

    async fn fetch_all<T>(&mut self, statement: &T) -> Result<Vec<Row>>
    where
        T: SqlxBinder + Send + Sync;

    async fn execute_statement<T>(&mut self, statement: &T) -> Result<StatementResult>
    where
        T: SqlxBinder + Send + Sync;

    fn supports_returning(&self) -> bool;

    fn max_params(&self) -> usize;

    /// Returns the SQL query builder used to render backend-specific
    /// expressions (e.g. pattern matching) for this executor's dialect.
    fn as_sql_query_builder(&self) -> &dyn SqlQueryBuilder;

    /// Rejects models that aren't allowed in this executor's context (e.g.
    /// application models used in migrations).
    fn ensure_model_allowed<T: Model>(&self) -> Result<()>;

    async fn begin_transaction<'a>(&'a mut self) -> Result<Transaction<'a>>;
}

#[async_trait]
impl RawExecutor for &Database {
    async fn fetch_option<T>(&mut self, statement: &T) -> Result<Option<Row>>
    where
        T: SqlxBinder + Send + Sync,
    {
        let result = match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => inner.fetch_option(statement).await?.map(Row::Sqlite),
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => {
                inner.fetch_option(statement).await?.map(Row::Postgres)
            }
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => inner.fetch_option(statement).await?.map(Row::MySql),
        };

        Ok(result)
    }

    async fn fetch_all<T>(&mut self, statement: &T) -> Result<Vec<Row>>
    where
        T: SqlxBinder + Send + Sync,
    {
        let result = match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => inner
                .fetch_all(statement)
                .await?
                .into_iter()
                .map(Row::Sqlite)
                .collect(),
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => inner
                .fetch_all(statement)
                .await?
                .into_iter()
                .map(Row::Postgres)
                .collect(),
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => inner
                .fetch_all(statement)
                .await?
                .into_iter()
                .map(Row::MySql)
                .collect(),
        };

        Ok(result)
    }

    async fn execute_statement<T>(&mut self, statement: &T) -> Result<StatementResult>
    where
        T: SqlxBinder + Send + Sync,
    {
        let result = match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => inner.execute_statement(statement).await?,
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => inner.execute_statement(statement).await?,
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => inner.execute_statement(statement).await?,
        };

        Ok(result)
    }

    fn supports_returning(&self) -> bool {
        (*self).supports_returning()
    }

    fn max_params(&self) -> usize {
        match &*self.inner {
            // https://sqlite.org/limits.html#max_variable_number
            // Assuming SQLite > 3.32.0 (2020-05-22)
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(_) => 32766,
            // https://www.postgresql.org/docs/18/protocol-message-formats.html#PROTOCOL-MESSAGE-FORMATS-BIND
            // The number of parameter format codes is Int16
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(_) => 65535,
            // https://dev.mysql.com/doc/dev/mysql-server/9.5.0/page_protocol_com_stmt_prepare.html#sect_protocol_com_stmt_prepare_response
            // The number of parameter returned in the COM_STMT_PREPARE_OK
            // packet is int<2>
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(_) => 65535,
        }
    }

    fn as_sql_query_builder(&self) -> &dyn SqlQueryBuilder {
        &**self
    }

    fn ensure_model_allowed<T: Model>(&self) -> Result<()> {
        Database::ensure_model_allowed::<T>(self)
    }

    async fn begin_transaction<'a>(&'a mut self) -> Result<Transaction<'a>> {
        self.begin().await
    }
}

#[async_trait]
impl RawExecutor for Transaction<'_> {
    async fn fetch_option<T>(&mut self, statement: &T) -> Result<Option<Row>>
    where
        T: SqlxBinder + Send + Sync,
    {
        self.fetch_option::<T>(statement).await
    }

    async fn fetch_all<T>(&mut self, statement: &T) -> Result<Vec<Row>>
    where
        T: SqlxBinder + Send + Sync,
    {
        self.fetch_all::<T>(statement).await
    }

    async fn execute_statement<T>(&mut self, statement: &T) -> Result<StatementResult>
    where
        T: SqlxBinder + Send + Sync,
    {
        self.execute_statement::<T>(statement).await
    }

    fn supports_returning(&self) -> bool {
        match &self.inner {
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(_) => true,
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(_) => true,
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(_) => false,
        }
    }

    fn max_params(&self) -> usize {
        match &self.inner {
            // https://sqlite.org/limits.html#max_variable_number
            // Assuming SQLite > 3.32.0 (2020-05-22)
            #[cfg(feature = "sqlite")]
            TransactionImpl::Sqlite(_) => 32766,
            // https://www.postgresql.org/docs/18/protocol-message-formats.html#PROTOCOL-MESSAGE-FORMATS-BIND
            // The number of parameter format codes is Int16
            #[cfg(feature = "postgres")]
            TransactionImpl::Postgres(_) => 65535,
            // https://dev.mysql.com/doc/dev/mysql-server/9.5.0/page_protocol_com_stmt_prepare.html#sect_protocol_com_stmt_prepare_response
            // The number of parameter returned in the COM_STMT_PREPARE_OK
            // packet is int<2>
            #[cfg(feature = "mysql")]
            TransactionImpl::MySql(_) => 65535,
        }
    }

    fn as_sql_query_builder(&self) -> &dyn SqlQueryBuilder {
        self
    }

    fn ensure_model_allowed<T: Model>(&self) -> Result<()> {
        check_model_allowed::<T>(self.context)
    }

    async fn begin_transaction<'b>(&'b mut self) -> Result<Transaction<'b>> {
        self.begin().await
    }
}

#[async_trait]
impl<E: RawExecutor + Send> RawExecutor for &mut E {
    async fn fetch_option<T>(&mut self, statement: &T) -> Result<Option<Row>>
    where
        T: SqlxBinder + Send + Sync,
    {
        (**self).fetch_option::<T>(statement).await
    }

    async fn fetch_all<T>(&mut self, statement: &T) -> Result<Vec<Row>>
    where
        T: SqlxBinder + Send + Sync,
    {
        (**self).fetch_all::<T>(statement).await
    }

    async fn execute_statement<T>(&mut self, statement: &T) -> Result<StatementResult>
    where
        T: SqlxBinder + Send + Sync,
    {
        (**self).execute_statement::<T>(statement).await
    }

    fn supports_returning(&self) -> bool {
        (**self).supports_returning()
    }

    fn max_params(&self) -> usize {
        (**self).max_params()
    }

    fn as_sql_query_builder(&self) -> &dyn SqlQueryBuilder {
        (**self).as_sql_query_builder()
    }

    fn ensure_model_allowed<T: Model>(&self) -> Result<()> {
        (**self).ensure_model_allowed::<T>()
    }

    async fn begin_transaction<'a>(&'a mut self) -> Result<Transaction<'a>> {
        (**self).begin_transaction().await
    }
}

/// Marker trait for DB field types that behave like texts.
pub trait TextField: ToDbFieldValue {}

#[derive(Debug, Clone, Copy)]
enum DatabaseContext {
    Default,
    InMigration,
}

/// Rejects models that don't match the given database context: application
/// models cannot be used in migrations, and migration models cannot be used
/// outside of them. Shared between [`Database`] and [`Transaction`].
fn check_model_allowed<T: Model>(context: DatabaseContext) -> Result<()> {
    match (context, T::MODEL_TYPE) {
        (DatabaseContext::InMigration, ModelType::Application) => Err(
            DatabaseError::MigrationError(migrations::MigrationEngineError::Custom(format!(
                "application model `{}` cannot be used in migrations; use a migration model",
                std::any::type_name::<T>()
            ))),
        ),
        (DatabaseContext::Default, ModelType::Migration) => Err(DatabaseError::MigrationError(
            migrations::MigrationEngineError::Custom(format!(
                "migration model `{}` cannot be used outside migrations; use an application model",
                std::any::type_name::<T>()
            )),
        )),
        _ => Ok(()),
    }
}

/// A database connection structure that holds the connection to the database.
///
/// It is used to execute queries and interact with the database. The connection
/// is established when the structure is created and closed when
/// [`Self::close()`] is called.
#[derive(Debug, Clone)]
pub struct Database {
    inner: Arc<DatabaseImpl>,
    context: DatabaseContext,
}

#[derive(Debug)]
enum DatabaseImpl {
    #[cfg(feature = "sqlite")]
    Sqlite(DatabaseSqlite),
    #[cfg(feature = "postgres")]
    Postgres(DatabasePostgres),
    #[cfg(feature = "mysql")]
    MySql(DatabaseMySql),
}

/// A [`SqlxBinder`] wrapping a raw SQL string and its bound values, letting
/// raw queries reuse the same [`Database::fetch_all`] path as
/// `sea_query`-built statements.
struct RawStatement<'a> {
    sql: &'a str,
    values: SqlxValues,
}

impl SqlxBinder for RawStatement<'_> {
    fn build_sqlx<T>(&self, _query_builder: T) -> (String, SqlxValues)
    where
        T: sea_query::QueryBuilder,
    {
        (self.sql.to_owned(), self.values.clone())
    }
}

impl Database {
    /// Creates a new database connection. The connection string should be in
    /// the format of the database URL.
    ///
    /// # Errors
    ///
    /// This method can return an error if the connection to the database could
    /// not be established.
    ///
    /// This method can return an error if the database URL is invalid.
    ///
    /// # Panics
    ///
    /// This method will panic if the database URL is not supported.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Database;
    ///
    /// #[tokio::main]
    /// async fn main() {
    ///     let db = Database::new("sqlite::memory:").await.unwrap();
    /// }
    /// ```
    pub async fn new<T: Into<String>>(url: T) -> Result<Self> {
        let url = url.into();

        #[cfg(feature = "sqlite")]
        if url.starts_with("sqlite:") {
            return Self::from_sqlite_pool(sqlx::SqlitePool::connect(&url).await?).await;
        }

        #[cfg(feature = "postgres")]
        if url.starts_with("postgresql:") {
            return Self::from_postgres_pool(sqlx::PgPool::connect(&url).await?).await;
        }

        #[cfg(feature = "mysql")]
        if url.starts_with("mysql:") {
            return Self::from_mysql_pool(sqlx::MySqlPool::connect(&url).await?).await;
        }

        panic!("Unsupported database URL: {url}");
    }

    /// Creates a database from an SQLite connection pool.
    ///
    /// See [`Database::from_postgres_pool`] for why to use this instead of
    /// [`Database::new`].
    ///
    /// # Errors
    ///
    /// This method can return an error if the database could not be
    /// initialized.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Database;
    /// use sqlx::SqlitePool;
    ///
    /// #[tokio::main]
    /// async fn main() {
    ///     let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    ///     let db = Database::from_sqlite_pool(pool).await.unwrap();
    /// }
    /// ```
    #[cfg(feature = "sqlite")]
    pub async fn from_sqlite_pool(pool: sqlx::SqlitePool) -> Result<Self> {
        let inner = DatabaseSqlite::from_pool(pool).await?;
        Ok(Self::from_impl(DatabaseImpl::Sqlite(inner)))
    }

    /// Creates a database from a PostgreSQL connection pool.
    ///
    /// Unlike [`Database::new`], this lets the caller set every option of the
    /// pool. The pool is shared, so a clone kept by the caller can still
    /// change it: for instance, credentials that expire, such as Amazon RDS
    /// IAM tokens, can be replaced with [`sqlx::Pool::set_connect_options`].
    ///
    /// # Errors
    ///
    /// This method can return an error if the database could not be
    /// initialized.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use cot::db::Database;
    /// use sqlx::postgres::{PgConnectOptions, PgPool};
    ///
    /// #[tokio::main]
    /// async fn main() {
    ///     let options = PgConnectOptions::new().username("cot").password("token");
    ///     let pool = PgPool::connect_with(options.clone()).await.unwrap();
    ///     let db = Database::from_postgres_pool(pool.clone()).await.unwrap();
    ///
    ///     // Later, before the token expires:
    ///     pool.set_connect_options(options.password("next token"));
    /// }
    /// ```
    #[cfg(feature = "postgres")]
    pub async fn from_postgres_pool(pool: sqlx::PgPool) -> Result<Self> {
        let inner = DatabasePostgres::from_pool(pool).await?;
        Ok(Self::from_impl(DatabaseImpl::Postgres(inner)))
    }

    /// Creates a database from a MySQL connection pool.
    ///
    /// See [`Database::from_postgres_pool`] for why to use this instead of
    /// [`Database::new`].
    ///
    /// # Errors
    ///
    /// This method can return an error if the database could not be
    /// initialized.
    #[cfg(feature = "mysql")]
    pub async fn from_mysql_pool(pool: sqlx::MySqlPool) -> Result<Self> {
        let inner = DatabaseMySql::from_pool(pool).await?;
        Ok(Self::from_impl(DatabaseImpl::MySql(inner)))
    }

    fn from_impl(inner: DatabaseImpl) -> Self {
        Self {
            inner: Arc::new(inner),
            context: DatabaseContext::Default,
        }
    }

    fn for_migration(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            context: DatabaseContext::InMigration,
        }
    }

    fn ensure_model_allowed<T: Model>(&self) -> Result<()> {
        check_model_allowed::<T>(self.context)
    }

    /// Closes the database connection.
    ///
    /// This method should be called when the database connection is no longer
    /// needed. The connection is closed and the resources are released.
    ///
    /// # Errors
    ///
    /// This method can return an error if the connection to the database could
    /// not be closed gracefully, for example, because the connection has
    /// already been dropped.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Database;
    ///
    /// #[tokio::main]
    /// async fn main() {
    ///     let db = Database::new("sqlite::memory:").await.unwrap();
    ///     db.close().await.unwrap();
    /// }
    /// ```
    pub async fn close(&self) -> Result<()> {
        match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => inner.close().await,
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => inner.close().await,
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => inner.close().await,
        }
    }

    /// Starts a new database transaction.
    ///
    /// # Errors
    ///
    /// Returns an error if the transaction could not be started.
    pub async fn begin(&self) -> Result<Transaction<'_>> {
        let inner = match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => {
                TransactionImpl::Sqlite(TransactionSqlite::new(inner.begin().await?))
            }
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => {
                TransactionImpl::Postgres(TransactionPostgres::new(inner.begin().await?))
            }
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => {
                TransactionImpl::MySql(TransactionMySql::new(inner.begin().await?))
            }
        };

        Ok(Transaction {
            inner,
            context: self.context,
        })
    }

    /// Inserts a new row into the database.
    ///
    /// Any field of `data` still set to [`Auto::Auto`] (typically an
    /// auto-incrementing primary key) will be populated with the value
    /// assigned by the database, becoming [`Auto::Fixed`] once this method
    /// returns successfully.
    ///
    /// # Errors
    ///
    /// This method can return an error if the row could not be inserted into
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Model, model};
    /// # use cot::db::migrations::{Field, Operation};
    /// # use cot::db::{Database, Identifier, DatabaseField};
    /// # use cot::Result;
    ///
    /// #[model]
    /// struct MyModel {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<()> {
    /// # const OPERATION: Operation = Operation::create_model()
    /// #     .table_name(Identifier::new("cot__my_model"))
    /// #     .fields(&[
    /// #         Field::new(Identifier::new("id"), <i32 as DatabaseField>::TYPE)
    /// #             .primary_key()
    /// #             .auto(),
    /// #     ])
    /// #     .build();
    ///
    /// let database = Database::new("sqlite::memory:").await?;
    /// # OPERATION.forwards(&database).await?;
    ///
    /// let mut my_model = MyModel { id: Auto::auto() };
    /// database.insert(&mut my_model).await?;
    /// assert!(matches!(my_model.id, Auto::Fixed(_)));
    /// # Ok(())
    /// # }
    /// ```
    pub async fn insert<T: Model>(&self, data: &mut T) -> Result<()> {
        let span = span!(Level::TRACE, "insert", table = %T::TABLE_NAME);

        Self::insert_or_update_generic(self, data, false)
            .instrument(span)
            .await
    }

    /// Inserts a new row into the database, or updates it if a row with the
    /// same primary key already exists.
    ///
    /// Any field of `data` still set to [`Auto::Auto`] (typically an
    /// auto-incrementing primary key) will be populated with the value
    /// assigned by the database, becoming [`Auto::Fixed`] once this method
    /// returns successfully.
    ///
    /// # Errors
    ///
    /// This method can return an error if the row could not be inserted into
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Model, model};
    /// # use cot::db::migrations::{Field, Operation};
    /// # use cot::db::{Database, Identifier, DatabaseField};
    /// # use cot::Result;
    ///
    /// #[model]
    /// struct MyModel {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<()> {
    /// # const OPERATION: Operation = Operation::create_model()
    /// #     .table_name(Identifier::new("cot__my_model"))
    /// #     .fields(&[
    /// #         Field::new(Identifier::new("id"), <i32 as DatabaseField>::TYPE)
    /// #             .primary_key()
    /// #             .auto(),
    /// #     ])
    /// #     .build();
    ///
    /// let database = Database::new("sqlite::memory:").await?;
    /// # OPERATION.forwards(&database).await?;
    ///
    /// let mut my_model = MyModel { id: Auto::auto() };
    /// database.insert_or_update(&mut my_model).await?;
    /// assert!(matches!(my_model.id, Auto::Fixed(_)));
    /// # Ok(())
    /// # }
    /// ```
    pub async fn insert_or_update<T: Model>(&self, data: &mut T) -> Result<()> {
        let span = span!(
            Level::TRACE,
            "insert_or_update",
            table = %T::TABLE_NAME
        );

        Self::insert_or_update_generic(self, data, true)
            .instrument(span)
            .await
    }

    async fn insert_or_update_generic<T: Model, E: RawExecutor>(
        mut executor: E,
        data: &mut T,
        update: bool,
    ) -> Result<()> {
        executor.ensure_model_allowed::<T>()?;
        let column_identifiers = T::COLUMNS
            .iter()
            .map(|column| Identifier::from(column.name.as_str()));
        let value_indices: Vec<_> = T::COLUMNS
            .iter()
            .enumerate()
            .map(|(i, _column)| i)
            .collect();
        let values = data
            .get_values(&value_indices)
            .into_iter()
            .map(ToDbFieldValue::to_db_field_value);

        let mut auto_col_ids = Vec::new();
        let mut auto_col_identifiers = Vec::new();
        let mut value_identifiers = Vec::new();
        let mut filtered_values = Vec::new();
        std::iter::zip(std::iter::zip(value_indices, column_identifiers), values).for_each(
            |((index, identifier), value)| match value {
                DbFieldValue::Auto => {
                    auto_col_ids.push(index);
                    auto_col_identifiers.push(identifier.into_column_ref());
                }
                DbFieldValue::Value(value) => {
                    value_identifiers.push(identifier);
                    filtered_values.push(value);
                }
            },
        );

        let mut insert_statement = sea_query::Query::insert()
            .into_table(T::TABLE_NAME)
            .columns(value_identifiers.iter().copied())
            .values(
                filtered_values
                    .into_iter()
                    .map(SimpleExpr::Value)
                    .collect::<Vec<_>>(),
            )
            .map_err(QueryBuildingError::SeaQuery)?
            .or_default_values()
            .to_owned();
        if update && !value_identifiers.is_empty() {
            insert_statement.on_conflict(
                OnConflict::column(T::PRIMARY_KEY_NAME)
                    .update_columns(value_identifiers)
                    .to_owned(),
            );
        }

        if auto_col_ids.is_empty() {
            executor.execute_statement(&insert_statement).await?;
        } else {
            let row = if executor.supports_returning() {
                insert_statement.returning(ReturningClause::Columns(auto_col_identifiers));

                executor
                    .fetch_option(&insert_statement)
                    .await?
                    .expect("query should return the primary key")
            } else {
                let result = executor.execute_statement(&insert_statement).await?;
                let row_id = result
                    .last_inserted_row_id
                    .expect("expected last inserted row ID if RETURNING clause is not supported");
                let query = sea_query::Query::select()
                    .from(T::TABLE_NAME)
                    .columns(auto_col_identifiers)
                    .and_where(sea_query::Expr::col(T::PRIMARY_KEY_NAME).eq(row_id))
                    .to_owned();
                executor.fetch_option(&query).await?.expect(
                    "expected a row returned from a SELECT if RETURNING clause is not supported",
                )
            };
            data.update_from_db(row, &auto_col_ids)?;
        }

        if update {
            trace!(primary_key = ?data.primary_key().to_db_field_value(), "Inserted or updated row");
        } else {
            trace!(primary_key = ?data.primary_key().to_db_field_value(), "Inserted row");
        }

        Ok(())
    }

    /// Updates an existing row in a database.
    ///
    /// Unlike [`Self::insert`] and [`Self::insert_or_update`], this method
    /// does not populate [`Auto`] fields: every field of `data`, including
    /// the primary key, must already be [`Auto::Fixed`] before calling this
    /// method.
    ///
    /// # Errors
    ///
    /// This method can return an error if the row could not be updated in
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    ///
    /// This method can return an error if the row with the given primary key
    /// could not be found in the database.
    ///
    /// # Panics
    ///
    /// This method will panic if any field of `data` is still set to
    /// [`Auto::Auto`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Model, model};
    /// # use cot::db::migrations::{Field, Operation};
    /// # use cot::db::{Database, Identifier, DatabaseField};
    /// # use cot::Result;
    ///
    /// #[model]
    /// struct MyModel {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    ///     name: String,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<()> {
    /// # const OPERATION: Operation = Operation::create_model()
    /// #     .table_name(Identifier::new("cot__my_model"))
    /// #     .fields(&[
    /// #         Field::new(Identifier::new("id"), <i32 as DatabaseField>::TYPE)
    /// #             .primary_key()
    /// #             .auto(),
    /// #         Field::new(Identifier::new("name"), <String as DatabaseField>::TYPE),
    /// #     ])
    /// #     .build();
    ///
    /// let database = Database::new("sqlite::memory:").await?;
    /// # OPERATION.forwards(&database).await?;
    ///
    /// let mut my_model = MyModel {
    ///     id: Auto::auto(),
    ///     name: "first".to_string(),
    /// };
    /// // The primary key must already be `Auto::Fixed` before calling `update`,
    /// // so insert the row first.
    /// database.insert(&mut my_model).await?;
    ///
    /// my_model.name = "second".to_string();
    /// database.update(&mut my_model).await?;
    /// assert_eq!(my_model.name, "second");
    /// # Ok(())
    /// # }
    /// ```
    pub async fn update<T: Model>(&self, data: &mut T) -> Result<()> {
        let span = span!(
            Level::TRACE,
            "update",
            table = %T::TABLE_NAME,
            primary_key = ?data.primary_key().to_db_field_value(),
        );

        Self::update_generic(self, data).instrument(span).await
    }

    async fn update_generic<T: Model, E: RawExecutor>(mut executor: E, data: &mut T) -> Result<()> {
        executor.ensure_model_allowed::<T>()?;
        let column_identifiers = T::COLUMNS
            .iter()
            .map(|column| Identifier::from(column.name.as_str()));
        let value_indices: Vec<_> = T::COLUMNS
            .iter()
            .enumerate()
            .map(|(i, _column)| i)
            .collect();
        let values = data
            .get_values(&value_indices)
            .into_iter()
            .map(ToDbFieldValue::to_db_field_value);

        let mut statement_values = Vec::new();
        std::iter::zip(column_identifiers, values).for_each(|(identifier, value)| match value {
            DbFieldValue::Auto => {
                panic!("Auto values are not supported in update queries");
            }
            DbFieldValue::Value(value) => {
                statement_values.push((identifier, SimpleExpr::Value(value)));
            }
        });

        let primary_key = data
            .primary_key()
            .to_db_field_value()
            .expect_value("primary key cannot be auto when updating");
        let update_statement = sea_query::Query::update()
            .table(T::TABLE_NAME)
            .values(statement_values)
            .and_where(sea_query::Expr::col(T::PRIMARY_KEY_NAME).eq(primary_key.clone()))
            .to_owned();

        let result = executor.execute_statement(&update_statement).await?;
        if result.rows_affected == RowsNum(0) {
            return Err(DatabaseError::RecordNotFound { primary_key });
        }

        trace!("Updated row");

        Ok(())
    }

    /// Bulk inserts multiple rows into the database.
    ///
    /// # Errors
    ///
    /// This method can return an error if the rows could not be inserted into
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    pub async fn bulk_insert<T: Model>(&self, data: &mut [T]) -> Result<()> {
        let span = span!(Level::TRACE, "bulk_insert", table = %T::TABLE_NAME, count = data.len());

        Self::bulk_insert_generic(self, data, false)
            .instrument(span)
            .await
    }

    /// Bulk inserts multiple rows into the database, or updates them if they
    /// already exist.
    ///
    /// # Errors
    ///
    /// This method can return an error if the rows could not be inserted into
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    pub async fn bulk_insert_or_update<T: Model>(&self, data: &mut [T]) -> Result<()> {
        let span = span!(
            Level::TRACE,
            "bulk_insert_or_update",
            table = %T::TABLE_NAME,
            count = data.len()
        );

        Self::bulk_insert_generic(self, data, true)
            .instrument(span)
            .await
    }

    async fn bulk_insert_generic<T: Model, E: RawExecutor + Send>(
        mut executor: E,
        data: &mut [T],
        update: bool,
    ) -> Result<()> {
        executor.ensure_model_allowed::<T>()?;
        if data.is_empty() {
            return Ok(());
        }

        let max_params = executor.max_params();

        let column_identifiers: Vec<_> = T::COLUMNS
            .iter()
            .map(|column| Identifier::from(column.name.as_str()))
            .collect();
        let value_indices: Vec<_> = (0..T::COLUMNS.len()).collect();

        // Determine which columns are Auto vs Value by examining the first
        // instance (all instances should have the same structure, as we
        // are inserting a single Model)
        let first_values = data[0]
            .get_values(&value_indices)
            .into_iter()
            .map(ToDbFieldValue::to_db_field_value)
            .collect::<Vec<_>>();

        let mut auto_col_ids = Vec::new();
        let mut auto_col_identifiers = Vec::new();
        let mut value_column_indices = Vec::new();
        let mut value_identifiers = Vec::new();

        for (index, (identifier, value)) in
            std::iter::zip(column_identifiers.iter(), first_values.iter()).enumerate()
        {
            match value {
                DbFieldValue::Auto => {
                    auto_col_ids.push(index);
                    auto_col_identifiers.push((*identifier).into_column_ref());
                }
                DbFieldValue::Value(_) => {
                    value_column_indices.push(index);
                    value_identifiers.push(*identifier);
                }
            }
        }

        let num_value_fields = value_identifiers.len();

        if num_value_fields > max_params {
            return Err(DatabaseError::BulkInsertModelTooLarge {
                field_count: num_value_fields,
                limit: max_params,
            });
        }

        let batch_size = max_params
            .checked_div(num_value_fields)
            .ok_or(DatabaseError::BulkInsertNoValueColumns)?;

        if data.len() <= batch_size && (auto_col_ids.is_empty() || executor.supports_returning()) {
            Self::bulk_insert_chunk_generic(
                executor,
                data,
                update,
                &value_identifiers,
                &value_column_indices,
                &auto_col_ids,
                &auto_col_identifiers,
            )
            .await?;
        } else {
            let mut transaction = executor.begin_transaction().await?;
            for chunk in data.chunks_mut(batch_size) {
                Self::bulk_insert_chunk_generic(
                    &mut transaction,
                    chunk,
                    update,
                    &value_identifiers,
                    &value_column_indices,
                    &auto_col_ids,
                    &auto_col_identifiers,
                )
                .await?;
            }
            transaction.commit().await?;
        }

        Ok(())
    }

    async fn bulk_insert_chunk_generic<T: Model, E: RawExecutor + Send>(
        mut executor: E,
        chunk: &mut [T],
        update: bool,
        value_identifiers: &[Identifier],
        value_column_indices: &[usize],
        auto_col_ids: &[usize],
        auto_col_identifiers: &[ColumnRef],
    ) -> Result<()> {
        let mut insert_statement = sea_query::Query::insert()
            .into_table(T::TABLE_NAME)
            .columns(value_identifiers.iter().copied())
            .to_owned();

        // Add values for each instance in the chunk
        for instance in chunk.iter() {
            let values = instance.get_values(value_column_indices);
            let db_values: Vec<_> = values
                .into_iter()
                .map(|v| match v.to_db_field_value() {
                    DbFieldValue::Value(val) => val,
                    DbFieldValue::Auto => {
                        unreachable!(
                            "Expected `Value` for a value column, but found `Auto` when running \
                            a bulk insert"
                        )
                    }
                })
                .map(SimpleExpr::Value)
                .collect();

            debug_assert!(!db_values.is_empty(), "expected at least 1 value field");
            insert_statement
                .values(db_values)
                .map_err(QueryBuildingError::SeaQuery)?;
        }

        if update {
            let update_cols: Vec<_> = value_identifiers
                .iter()
                .filter(|id| **id != T::PRIMARY_KEY_NAME)
                .copied()
                .collect();
            insert_statement.on_conflict(
                OnConflict::column(T::PRIMARY_KEY_NAME)
                    .update_columns(update_cols)
                    .to_owned(),
            );
        }

        if auto_col_ids.is_empty() {
            executor.execute_statement(&insert_statement).await?;
        } else if executor.supports_returning() {
            // PostgreSQL/SQLite: Use RETURNING clause
            insert_statement.returning(ReturningClause::Columns(auto_col_identifiers.to_vec()));

            let rows = executor.fetch_all(&insert_statement).await?;
            if rows.len() != chunk.len() {
                return Err(DatabaseError::BulkInsertReturnDataInvalid {
                    expected: chunk.len(),
                    actual: rows.len(),
                });
            }

            for (instance, row) in chunk.iter_mut().zip(rows) {
                instance.update_from_db(row, auto_col_ids)?;
            }
        } else {
            // MySQL: Use LAST_INSERT_ID() and fetch rows
            let result = executor.execute_statement(&insert_statement).await?;
            let first_id = result.last_inserted_row_id.ok_or_else(|| {
                DatabaseError::BulkInsertReturnDataInvalid {
                    expected: chunk.len(),
                    actual: 0,
                }
            })?;

            // Fetch the inserted rows using a SELECT query
            // Note: This assumes IDs are consecutive, which is generally safe
            // for auto_increment but could fail with concurrent
            // inserts
            let query = sea_query::Query::select()
                .from(T::TABLE_NAME)
                .columns(auto_col_identifiers.iter().cloned())
                .and_where(
                    sea_query::Expr::col(T::PRIMARY_KEY_NAME).gte(first_id).and(
                        sea_query::Expr::col(T::PRIMARY_KEY_NAME).lt(first_id
                            + <u64 as TryFrom<usize>>::try_from(chunk.len())
                                .expect("chunk length fits in u64")),
                    ),
                )
                .order_by(T::PRIMARY_KEY_NAME, sea_query::Order::Asc)
                .to_owned();

            let rows = executor.fetch_all(&query).await?;
            if rows.len() != chunk.len() {
                return Err(DatabaseError::BulkInsertReturnDataInvalid {
                    expected: chunk.len(),
                    actual: rows.len(),
                });
            }

            for (instance, row) in chunk.iter_mut().zip(rows) {
                instance.update_from_db(row, auto_col_ids)?;
            }
        }

        if update {
            trace!(count = chunk.len(), "Inserted or updated rows");
        } else {
            trace!(count = chunk.len(), "Inserted rows");
        }

        Ok(())
    }

    /// Executes the given query and returns the results converted to the model
    /// type.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the data in the database is not
    /// compatible with the model (usually meaning the migrations haven't been
    /// generated or applied).
    ///
    /// Can return an error if the database connection is lost.
    pub async fn query<T: Model>(&self, query: &Query<T>) -> Result<Vec<T>> {
        Self::query_generic(self, query).await
    }

    async fn query_generic<T: Model, E: RawExecutor>(
        mut executor: E,
        query: &Query<T>,
    ) -> Result<Vec<T>> {
        executor.ensure_model_allowed::<T>()?;
        let columns_to_get: Vec<_> = T::COLUMNS.iter().map(|column| column.name).collect();
        let mut select = sea_query::Query::select();
        select.columns(columns_to_get).from(T::TABLE_NAME);
        query.add_filter_to_statement(&mut select, executor.as_sql_query_builder())?;
        query.add_order_by_to_statement(&mut select, executor.as_sql_query_builder())?;
        query.add_limit_to_statement(&mut select);
        query.add_offset_to_statement(&mut select);

        let rows = executor.fetch_all(&select).await?;
        let result = rows.into_iter().map(T::from_db).collect::<Result<_>>()?;

        Ok(result)
    }

    /// Returns the first row that matches the given query. If no rows match the
    /// query, returns `None`.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the model doesn't exist in the
    /// database (usually meaning the migrations haven't been generated or
    /// applied).
    ///
    /// Can return an error if the database connection is lost.
    pub async fn get<T: Model>(&self, query: &Query<T>) -> Result<Option<T>> {
        Self::get_generic(self, query).await
    }

    async fn get_generic<T: Model, E: RawExecutor>(
        mut executor: E,
        query: &Query<T>,
    ) -> Result<Option<T>> {
        executor.ensure_model_allowed::<T>()?;
        let columns_to_get: Vec<_> = T::COLUMNS.iter().map(|column| column.name).collect();
        let mut select = sea_query::Query::select();
        select.columns(columns_to_get).from(T::TABLE_NAME);
        query.add_filter_to_statement(&mut select, executor.as_sql_query_builder())?;
        select.limit(1);

        let row = executor.fetch_option(&select).await?;

        let result = match row {
            Some(row) => Some(T::from_db(row)?),
            None => None,
        };
        Ok(result)
    }

    /// Returns whether a row exists that matches the given query.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the model doesn't exist in the
    /// database (usually meaning the migrations haven't been generated or
    /// applied).
    ///
    /// Can return an error if the database connection is lost.
    pub async fn exists<T: Model>(&self, query: &Query<T>) -> Result<bool> {
        Self::exists_generic(self, query).await
    }

    async fn exists_generic<T: Model, E: RawExecutor>(
        mut executor: E,
        query: &Query<T>,
    ) -> Result<bool> {
        executor.ensure_model_allowed::<T>()?;
        let mut select = sea_query::Query::select();
        select.expr(sea_query::Expr::value(1)).from(T::TABLE_NAME);
        query.add_filter_to_statement(&mut select, executor.as_sql_query_builder())?;
        select.limit(1);

        let rows = executor.fetch_option(&select).await?;

        Ok(rows.is_some())
    }

    /// Returns the number of rows that match the given query.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the model doesn't exist in the
    /// database (usually meaning the migrations haven't been generated or
    /// applied).
    ///
    /// Can return an error if the database connection is lost.
    pub async fn count<T: Model>(&self, query: &Query<T>) -> Result<u64> {
        Self::count_generic(self, query).await
    }

    async fn count_generic<T: Model, E: RawExecutor>(
        mut executor: E,
        query: &Query<T>,
    ) -> Result<u64> {
        let mut select = sea_query::Query::select();
        select
            .from(T::TABLE_NAME)
            .expr(sea_query::Expr::col(sea_query::Asterisk).count());
        query.add_filter_to_statement(&mut select, executor.as_sql_query_builder())?;

        let row = executor.fetch_option(&select).await?;
        let count = match row {
            #[expect(clippy::cast_sign_loss)]
            Some(row) => row.get::<i64>(0)? as u64,
            None => 0,
        };
        Ok(count)
    }

    /// Deletes all rows that match the given query.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the model doesn't exist in the
    /// database (usually meaning the migrations haven't been generated or
    /// applied).
    ///
    /// Can return an error if the database connection is lost.
    pub async fn delete<T: Model>(&self, query: &Query<T>) -> Result<StatementResult> {
        Self::delete_generic(self, query).await
    }

    async fn delete_generic<T: Model, E: RawExecutor>(
        mut executor: E,
        query: &Query<T>,
    ) -> Result<StatementResult> {
        executor.ensure_model_allowed::<T>()?;
        let mut delete = sea_query::Query::delete();
        delete.from_table(T::TABLE_NAME);
        query.add_filter_to_statement(&mut delete, executor.as_sql_query_builder())?;

        executor.execute_statement(&delete).await
    }

    /// Executes a raw SQL query.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// Can return an error if the database connection is lost.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Database;
    ///
    /// # #[tokio::main]
    /// # async fn main() -> cot::Result<()> {
    /// let db = Database::new("sqlite::memory:").await?;
    /// db.raw("CREATE TABLE test (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT)")
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn raw(&self, query: &str) -> Result<StatementResult> {
        self.raw_with(query, &[]).await
    }

    /// Executes a raw SQL query with parameters.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// Can return an error if the database connection is lost.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Database;
    ///
    /// # #[tokio::main]
    /// # async fn main() -> cot::Result<()> {
    /// let db = Database::new("sqlite::memory:").await?;
    /// db.raw("CREATE TABLE test (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT)")
    ///     .await?;
    /// db.raw_with("SELECT * FROM test WHERE id = ?", &[&1])
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn raw_with(
        &self,
        query: &str,
        values: &[&dyn ToDbValue],
    ) -> Result<StatementResult> {
        let values = values
            .iter()
            .map(ToDbValue::to_db_value)
            .collect::<Vec<_>>();
        let values = SqlxValues(sea_query::Values(values));

        let result = match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => inner.raw_with(query, values).await?,
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => inner.raw_with(query, values).await?,
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => inner.raw_with(query, values).await?,
        };

        Ok(result)
    }

    fn supports_returning(&self) -> bool {
        match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(_) => true,
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(_) => true,
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(_) => false,
        }
    }

    /// Executes a raw SQL query and maps the results to a model type.
    ///
    /// Unlike [`Database::raw`], this method returns the rows as model objects
    /// by applying the model's [`Model::from_db`] mapping.
    ///
    /// # Safety
    ///
    /// This method executes the raw SQL string without any sanitization.
    /// Callers are responsible for ensuring the query is safe.
    ///
    /// # Errors
    ///
    /// Returns an error if the query is invalid, if the model doesn't exist in
    /// the database, or if the database connection is lost.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Database, model};
    ///
    /// #[model]
    /// struct User {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    ///     username: String,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> cot::Result<()> {
    /// let db = Database::new("sqlite::memory:").await?;
    /// db.raw("CREATE TABLE user (id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT)")
    ///     .await?;
    /// db.raw("INSERT INTO user (username) VALUES ('jondoe')")
    ///     .await?;
    ///
    /// let users = db.raw_as::<User>("SELECT * FROM user").await?;
    /// assert_eq!(users.len(), 1);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn raw_as<T: Model>(&self, query: &str) -> Result<Vec<T>> {
        self.raw_as_with(query, &[]).await
    }

    /// Executes a raw SQL query with parameters and maps the results to a
    /// model type.
    ///
    /// Unlike [`Database::raw_with`], this method returns the rows as model
    /// objects by applying the model's [`Model::from_db`] mapping.
    ///
    /// # Safety
    ///
    /// This method executes the raw SQL string without any sanitization.
    /// Callers are responsible for ensuring the query is safe. The bound
    /// `values`, however, are passed to the database driver separately from
    /// the query text and are safe from SQL injection.
    ///
    /// # Errors
    ///
    /// Returns an error if the query is invalid, if the model doesn't exist in
    /// the database, or if the database connection is lost.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::{Auto, Database, model};
    ///
    /// #[model]
    /// struct User {
    ///     #[model(primary_key)]
    ///     id: Auto<i32>,
    ///     username: String,
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> cot::Result<()> {
    /// let db = Database::new("sqlite::memory:").await?;
    /// db.raw("CREATE TABLE user (id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT)")
    ///     .await?;
    /// db.raw("INSERT INTO user (username) VALUES ('jondoe')")
    ///     .await?;
    ///
    /// let users = db
    ///     .raw_as_with::<User>("SELECT * FROM user WHERE username = ?", &[&"jondoe"])
    ///     .await?;
    /// assert_eq!(users.len(), 1);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn raw_as_with<T: Model>(
        &self,
        query: &str,
        values: &[&dyn ToDbValue],
    ) -> Result<Vec<T>> {
        self.ensure_model_allowed::<T>()?;
        let values = values
            .iter()
            .map(ToDbValue::to_db_value)
            .collect::<Vec<_>>();
        let values = SqlxValues(sea_query::Values(values));

        let mut executor: &Database = self;
        let rows = executor
            .fetch_all(&RawStatement { sql: query, values })
            .await?;
        rows.into_iter().map(T::from_db).collect::<Result<_>>()
    }

    async fn execute_schema<T: SchemaStatementBuilder>(
        &self,
        statement: T,
    ) -> Result<StatementResult> {
        let result = match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => inner.execute_schema(statement).await?,
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => inner.execute_schema(statement).await?,
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => inner.execute_schema(statement).await?,
        };

        Ok(result)
    }
}

impl ColumnTypeMapper for Database {
    fn sea_query_column_type_for(&self, column_type: ColumnType) -> sea_query::ColumnType {
        match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => inner.sea_query_column_type_for(column_type),
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => inner.sea_query_column_type_for(column_type),
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => inner.sea_query_column_type_for(column_type),
        }
    }
}

impl LikeExprBuilder for Database {
    fn like_expr(
        &self,
        lhs: SimpleExpr,
        glob_pattern: &str,
        case_sensitivity: CaseSensitivity,
    ) -> std::result::Result<SimpleExpr, QueryBuildingError> {
        match &*self.inner {
            #[cfg(feature = "sqlite")]
            DatabaseImpl::Sqlite(inner) => inner.like_expr(lhs, glob_pattern, case_sensitivity),
            #[cfg(feature = "postgres")]
            DatabaseImpl::Postgres(inner) => inner.like_expr(lhs, glob_pattern, case_sensitivity),
            #[cfg(feature = "mysql")]
            DatabaseImpl::MySql(inner) => inner.like_expr(lhs, glob_pattern, case_sensitivity),
        }
    }
}

/// A trait that provides a backend for the database.
///
/// This trait is used to provide a backend for the database.
#[cfg_attr(test, automock)]
#[async_trait]
pub trait DatabaseBackend: Send {
    /// Inserts a new row into the database, or updates an existing row if it
    /// already exists.
    ///
    /// Any field of `data` still set to [`Auto::Auto`] (typically an
    /// auto-incrementing primary key) will be populated with the value
    /// assigned by the database, becoming [`Auto::Fixed`] once this method
    /// returns successfully.
    ///
    /// # Errors
    ///
    /// This method can return an error if the row could not be inserted into
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    async fn insert_or_update<T: Model>(&mut self, data: &mut T) -> Result<()>;

    /// Inserts a new row into the database.
    ///
    /// Any field of `data` still set to [`Auto::Auto`] (typically an
    /// auto-incrementing primary key) will be populated with the value
    /// assigned by the database, becoming [`Auto::Fixed`] once this method
    /// returns successfully.
    ///
    /// # Errors
    ///
    /// This method can return an error if the row could not be inserted into
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    async fn insert<T: Model>(&mut self, data: &mut T) -> Result<()>;

    /// Updates an existing row in the database.
    ///
    /// Unlike [`Self::insert`] and [`Self::insert_or_update`], this method
    /// does not populate [`Auto`] fields: every field of `data`, including
    /// the primary key, must already be [`Auto::Fixed`] before calling this
    /// method.
    ///
    /// # Errors
    ///
    /// This method can return an error if the row could not be updated in the
    /// database, for instance because the migrations haven't been applied, or
    /// there was a problem with the database connection.
    ///
    /// # Panics
    ///
    /// This method will panic if any field of `data` is still set to
    /// [`Auto::Auto`].
    async fn update<T: Model>(&mut self, data: &mut T) -> Result<()>;

    /// Bulk inserts multiple rows into the database.
    ///
    /// # Errors
    ///
    /// This method can return an error if the rows could not be inserted into
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    async fn bulk_insert<T: Model>(&mut self, data: &mut [T]) -> Result<()>;

    /// Bulk inserts multiple rows into the database, or updates existing rows
    /// if they already exist.
    ///
    /// # Errors
    ///
    /// This method can return an error if the rows could not be inserted into
    /// the database, for instance because the migrations haven't been
    /// applied, or there was a problem with the database connection.
    async fn bulk_insert_or_update<T: Model>(&mut self, data: &mut [T]) -> Result<()>;

    /// Executes a query and returns the results converted to the model type.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the data in the database is not
    /// compatible with the model (usually meaning the migrations haven't been
    /// generated or applied).
    ///
    /// Can return an error if the database connection is lost.
    async fn query<T: Model>(&mut self, query: &Query<T>) -> Result<Vec<T>>;

    /// Returns the first row that matches the given query. If no rows match the
    /// query, returns `None`.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the model doesn't exist in the
    /// database (usually meaning the migrations haven't been generated or
    /// applied).
    ///
    /// Can return an error if the database connection is lost.
    async fn get<T: Model>(&mut self, query: &Query<T>) -> Result<Option<T>>;

    /// Returns whether a row exists that matches the given query.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the model doesn't exist in the
    /// database (usually meaning the migrations haven't been generated or
    /// applied).
    ///
    /// Can return an error if the database connection is lost.
    async fn exists<T: Model>(&mut self, query: &Query<T>) -> Result<bool>;

    /// Returns the number of rows that match the given query.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the model doesn't exist in the
    /// database (usually meaning the migrations haven't been generated or
    /// applied).
    ///
    /// Can return an error if the database connection is lost.
    async fn count<T: Model>(&mut self, query: &Query<T>) -> Result<u64>;

    /// Deletes all rows that match the given query.
    ///
    /// # Errors
    ///
    /// This method can return an error if the query is invalid.
    ///
    /// This method can return an error if the model doesn't exist in the
    /// database (usually meaning the migrations haven't been generated or
    /// applied).
    ///
    /// Can return an error if the database connection is lost.
    async fn delete<T: Model>(&mut self, query: &Query<T>) -> Result<StatementResult>;
}

#[async_trait]
impl<DB: DatabaseBackend + ?Sized + Send> DatabaseBackend for &mut DB {
    async fn insert_or_update<T: Model>(&mut self, data: &mut T) -> Result<()> {
        (**self).insert_or_update(data).await
    }

    async fn insert<T: Model>(&mut self, data: &mut T) -> Result<()> {
        (**self).insert(data).await
    }

    async fn update<T: Model>(&mut self, data: &mut T) -> Result<()> {
        (**self).update(data).await
    }

    async fn bulk_insert<T: Model>(&mut self, data: &mut [T]) -> Result<()> {
        (**self).bulk_insert(data).await
    }

    async fn bulk_insert_or_update<T: Model>(&mut self, data: &mut [T]) -> Result<()> {
        (**self).bulk_insert_or_update(data).await
    }

    async fn query<T: Model>(&mut self, query: &Query<T>) -> Result<Vec<T>> {
        (**self).query(query).await
    }

    async fn get<T: Model>(&mut self, query: &Query<T>) -> Result<Option<T>> {
        (**self).get(query).await
    }

    async fn exists<T: Model>(&mut self, query: &Query<T>) -> Result<bool> {
        (**self).exists(query).await
    }

    async fn count<T: Model>(&mut self, query: &Query<T>) -> Result<u64> {
        (**self).count(query).await
    }

    async fn delete<T: Model>(&mut self, query: &Query<T>) -> Result<StatementResult> {
        (**self).delete(query).await
    }
}

#[async_trait]
impl DatabaseBackend for &Database {
    async fn insert_or_update<T: Model>(&mut self, data: &mut T) -> Result<()> {
        Database::insert_or_update_generic(*self, data, true).await
    }

    async fn insert<T: Model>(&mut self, data: &mut T) -> Result<()> {
        Database::insert_or_update_generic(*self, data, false).await
    }

    async fn update<T: Model>(&mut self, data: &mut T) -> Result<()> {
        Database::update_generic(*self, data).await
    }

    async fn bulk_insert<T: Model>(&mut self, data: &mut [T]) -> Result<()> {
        Database::bulk_insert_generic(*self, data, false).await
    }

    async fn bulk_insert_or_update<T: Model>(&mut self, data: &mut [T]) -> Result<()> {
        Database::bulk_insert_generic(*self, data, true).await
    }

    async fn query<T: Model>(&mut self, query: &Query<T>) -> Result<Vec<T>> {
        Database::query_generic(*self, query).await
    }

    async fn get<T: Model>(&mut self, query: &Query<T>) -> Result<Option<T>> {
        Database::get_generic(*self, query).await
    }

    async fn exists<T: Model>(&mut self, query: &Query<T>) -> Result<bool> {
        Database::exists_generic(*self, query).await
    }

    async fn count<T: Model>(&mut self, query: &Query<T>) -> Result<u64> {
        Database::count_generic(*self, query).await
    }

    async fn delete<T: Model>(&mut self, query: &Query<T>) -> Result<StatementResult> {
        Database::delete_generic(*self, query).await
    }
}

/// Result of a statement execution.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StatementResult {
    rows_affected: RowsNum,
    last_inserted_row_id: Option<u64>,
}

impl StatementResult {
    /// Creates a new statement result with the given number of rows affected.
    #[must_use]
    #[cfg(test)]
    fn new(rows_affected: RowsNum) -> Self {
        Self {
            rows_affected,
            last_inserted_row_id: None,
        }
    }

    /// Returns the number of rows affected by the query.
    #[must_use]
    pub fn rows_affected(&self) -> RowsNum {
        self.rows_affected
    }

    /// Returns the ID of the last inserted row.
    #[must_use]
    pub fn last_inserted_row_id(&self) -> Option<u64> {
        self.last_inserted_row_id
    }
}

/// A structure that holds the number of rows.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deref, Display)]
pub struct RowsNum(pub u64);

/// A wrapper over a value that can be either a fixed value or be automatically
/// generated by the database.
///
/// This is primarily used for auto-incrementing primary keys.
///
/// # Examples
///
/// ```
/// use cot::db::{Auto, Model, model};
/// # use cot::db::migrations::{Field, Operation};
/// # use cot::db::{Database, Identifier, DatabaseField};
/// # use cot::Result;
///
/// #[model]
/// struct MyModel {
///     #[model(primary_key)]
///     id: Auto<i32>,
/// }
///
/// # #[tokio::main]
/// # async fn main() -> Result<()> {
///
/// # const OPERATION: Operation = Operation::create_model()
/// #     .table_name(Identifier::new("cot__my_model"))
/// #     .fields(&[
/// #         Field::new(Identifier::new("id"), <i32 as DatabaseField>::TYPE)
/// #             .primary_key()
/// #             .auto(),
/// #     ])
/// #     .build();
///
/// let database = Database::new("sqlite::memory:").await?;
/// # OPERATION.forwards(&database).await?;
///
/// let mut my_model = MyModel { id: Auto::auto() };
/// my_model.save(&database).await?;
/// assert!(matches!(my_model.id, Auto::Fixed(_)));
///
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Default, Ord, PartialOrd)]
pub enum Auto<T> {
    /// A fixed value.
    Fixed(T),
    /// A value that will be automatically generated by the database.
    #[default]
    Auto,
}

impl<T> Auto<T> {
    /// Creates a new `Auto` instance that is automatically generated by the
    /// database.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Auto;
    ///
    /// let auto = Auto::<i32>::auto();
    /// assert!(matches!(auto, Auto::Auto));
    /// ```
    #[must_use]
    #[expect(clippy::self_named_constructors)]
    pub const fn auto() -> Self {
        Self::Auto
    }

    /// Creates a new `Auto` instance with a fixed value.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Auto;
    ///
    /// let auto = Auto::fixed(42);
    /// assert!(matches!(auto, Auto::Fixed(42)));
    /// assert_eq!(auto.unwrap(), 42);
    /// ```
    #[must_use]
    pub const fn fixed(value: T) -> Self {
        Self::Fixed(value)
    }

    /// Returns the value, if the object is the [`Auto::Fixed`] variant; panics
    /// otherwise.
    ///
    /// This is an equivalent of [`Option::unwrap`].
    ///
    /// # Panics
    ///
    /// If the object is the [`Auto::Auto`] variant.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Auto;
    ///
    /// let auto = Auto::fixed(42);
    /// assert_eq!(auto.unwrap(), 42);
    /// ```
    #[must_use]
    #[track_caller]
    pub fn unwrap(self) -> T {
        self.expect("called `Auto::unwrap()` on a `Auto::Auto` value")
    }

    /// Returns the value, if the object is the [`Auto::Fixed`] variant; panics
    /// with given message otherwise.
    ///
    /// This is an equivalent of [`Option::expect`].
    ///
    /// # Panics
    ///
    /// If the object is the [`Auto::Auto`] variant.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::Auto;
    ///
    /// let auto = Auto::fixed(42);
    /// assert_eq!(auto.expect("expected a fixed value"), 42);
    /// ```
    #[must_use]
    pub fn expect(self, message: &str) -> T {
        match self {
            Self::Fixed(value) => value,
            Self::Auto => panic!("{}", message),
        }
    }
}

impl<T> From<T> for Auto<T> {
    fn from(value: T) -> Self {
        Self::fixed(value)
    }
}

impl<T: FromStr> FromStr for Auto<T> {
    type Err = T::Err;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        T::from_str(s).map(Self::fixed)
    }
}

impl<T: Display> Display for Auto<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fixed(value) => Display::fmt(value, f),
            Self::Auto => panic!("Auto values cannot be displayed"),
        }
    }
}

impl<T: Serialize> Serialize for Auto<T> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Fixed(value) => value.serialize(serializer),
            Self::Auto => Err(serde::ser::Error::custom(
                "Auto::Auto values cannot be serialized",
            )),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Auto<T> {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        T::deserialize(deserializer).map(Self::Fixed)
    }
}

/// A wrapper over a string that has a limited length.
///
/// This type is used to represent a string that has a limited length in the
/// database. The length is specified as a const generic parameter. The string
/// is stored as a normal string in memory, but it is checked when it is
/// created to ensure that it is not longer than the specified limit.
///
/// # Database
///
/// This type is represented by the `VARCHAR` type in the database, with the
/// maximum length same as the limit specified in the type.
///
/// # Examples
///
/// ```
/// use cot::db::LimitedString;
///
/// let limited_string = LimitedString::<5>::new("test").unwrap();
/// assert_eq!(limited_string, "test");
///
/// let limited_string = LimitedString::<5>::new("too long");
/// assert!(limited_string.is_err());
/// ```
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deref, Display, Serialize, Deserialize,
)]
pub struct LimitedString<const LIMIT: u32>(String);

impl<const LIMIT: u32> PartialEq<&str> for LimitedString<LIMIT> {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}
impl<const LIMIT: u32> PartialEq<String> for LimitedString<LIMIT> {
    fn eq(&self, other: &String) -> bool {
        self.0 == *other
    }
}
impl<const LIMIT: u32> PartialEq<LimitedString<LIMIT>> for &str {
    fn eq(&self, other: &LimitedString<LIMIT>) -> bool {
        *self == other.0
    }
}
impl<const LIMIT: u32> PartialEq<LimitedString<LIMIT>> for String {
    fn eq(&self, other: &LimitedString<LIMIT>) -> bool {
        *self == other.0
    }
}

/// An error returned by [`LimitedString::new`] when the string is longer than
/// the specified limit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Error)]
#[error("string is too long ({length} > {LIMIT})")]
pub struct NewLimitedStringError<const LIMIT: u32> {
    pub(crate) length: usize,
}

impl<const LIMIT: u32> LimitedString<LIMIT> {
    /// Creates a new [`LimitedString`] instance.
    ///
    /// # Errors
    ///
    /// Returns an error if the string is longer than the specified limit.
    ///
    /// # Examples
    ///
    /// ```
    /// use cot::db::LimitedString;
    ///
    /// let limited_string = LimitedString::<5>::new("short");
    /// assert!(limited_string.is_ok());
    /// ```
    pub fn new(
        value: impl Into<String>,
    ) -> std::result::Result<Self, NewLimitedStringError<LIMIT>> {
        let value = value.into();
        let length = value.len();

        if length > LIMIT as usize {
            return Err(NewLimitedStringError { length });
        }
        Ok(Self(value))
    }
}

#[cfg(feature = "fake")]
impl<const LIMIT: u32> fake::Dummy<usize> for LimitedString<LIMIT> {
    fn dummy_with_rng<R: fake::rand::Rng + ?Sized>(len: &usize, rng: &mut R) -> Self {
        use fake::rand::distr::SampleString;

        assert!(
            *len <= LIMIT as usize,
            concat!(
                "len must be less than or equal to LIMIT (",
                stringify!(LIMIT),
                ")"
            )
        );

        let str: String = fake::rand::distr::Alphanumeric.sample_string(rng, *len);
        Self::new(str).unwrap()
    }
}

#[cfg(feature = "fake")]
impl<const LIMIT: u32> fake::Dummy<fake::Faker> for LimitedString<LIMIT> {
    fn dummy_with_rng<R: fake::rand::Rng + ?Sized>(_: &fake::Faker, rng: &mut R) -> Self {
        use fake::Fake;

        let len: usize = (0..LIMIT as usize).fake_with_rng(rng);
        len.fake_with_rng(rng)
    }
}

/// A type that represents a column type in the database.
///
/// # Examples
///
/// ```
/// use cot::db::{ColumnType, DatabaseField, DbFieldValue, FromDbValue, ToDbFieldValue};
///
/// struct MyDbType(pub String);
///
/// # impl FromDbValue for MyDbType {
/// #     fn from_sqlite(value: cot::db::impl_sqlite::SqliteValueRef<'_>) -> cot::db::Result<Self>
/// #     where
/// #         Self: Sized,
/// #     {
/// #         unimplemented!()
/// #     }
/// #
/// #     fn from_postgres(value: cot::db::impl_postgres::PostgresValueRef<'_>) -> cot::db::Result<Self>
/// #     where
/// #         Self: Sized,
/// #     {
/// #         unimplemented!()
/// #     }
/// #
/// #     fn from_mysql(value: cot::db::impl_mysql::MySqlValueRef<'_>) -> cot::db::Result<Self>
/// #     where
/// #         Self: Sized,
/// #     {
/// #         unimplemented!()
/// #     }
/// # }
/// #
/// # impl ToDbFieldValue for MyDbType {
/// #     fn to_db_field_value(&self) -> DbFieldValue {
/// #         unimplemented!()
/// #     }
/// # }
///
/// impl DatabaseField for MyDbType {
///     const TYPE: ColumnType = ColumnType::Text;
/// }
/// ```
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ColumnType {
    /// A boolean column type.
    Boolean,
    /// A tiny integer column type.
    TinyInteger,
    /// A small integer column type.
    SmallInteger,
    /// An integer column type.
    Integer,
    /// A big integer column type.
    BigInteger,
    /// A tiny unsigned integer column type.
    TinyUnsignedInteger,
    /// A small unsigned integer column type.
    SmallUnsignedInteger,
    /// An unsigned integer column type.
    UnsignedInteger,
    /// A big unsigned integer column type.
    BigUnsignedInteger,
    /// A float column type.
    Float,
    /// A double column type.
    Double,
    /// A time column type.
    Time,
    /// A date column type.
    Date,
    /// A date and time column type.
    DateTime,
    /// A date and time with time zone column type.
    DateTimeWithTimeZone,
    /// A text column type.
    Text,
    /// A blob column type.
    Blob,
    /// A string column type with a maximum length.
    String(u32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier() {
        let id = Identifier::new("test");
        assert_eq!(id.as_str(), "test");
    }

    #[test]
    fn column() {
        let column = Column::new(Identifier::new("test"));
        assert_eq!(column.name.as_str(), "test");
    }

    #[test]
    fn limited_string_new_within_limit() {
        let limited_string = LimitedString::<10>::new("short");
        assert!(limited_string.is_ok());
        assert_eq!(limited_string.unwrap(), "short");
    }

    #[test]
    fn limited_string_new_exceeds_limit() {
        let limited_string = LimitedString::<5>::new("too long");

        assert!(limited_string.is_err());
        let error = limited_string.unwrap_err();
        assert_eq!(error.to_string(), "string is too long (8 > 5)");
    }

    #[test]
    fn limited_string_new_exact_limit() {
        let limited_string = LimitedString::<5>::new("exact");
        assert!(limited_string.is_ok());
        assert_eq!(limited_string.unwrap(), "exact");
    }

    #[test]
    fn limited_string_eq() {
        assert_eq!(LimitedString::<5>::new("test").unwrap(), "test");
        assert_eq!("test", LimitedString::<5>::new("test").unwrap());
        assert_eq!(
            LimitedString::<5>::new("test").unwrap(),
            String::from("test"),
        );
        assert_eq!(
            String::from("test"),
            LimitedString::<5>::new("test").unwrap(),
        );
    }

    #[test]
    fn db_field_value_is_auto() {
        let auto_value = DbFieldValue::Auto;
        assert!(auto_value.is_auto());
        assert!(!auto_value.is_value());
    }

    #[test]
    fn db_field_value_is_value() {
        let value = DbFieldValue::Value(42.into());
        assert!(value.is_value());
        assert!(!value.is_auto());
    }

    #[test]
    fn db_field_value_unwrap() {
        let value = DbFieldValue::Value(42.into());
        assert_eq!(value.unwrap_value(), 42.into());
    }

    #[test]
    #[should_panic(expected = "called DbValue::unwrap_value() on a wrong DbValue variant")]
    fn db_field_value_unwrap_panic() {
        let auto_value = DbFieldValue::Auto;
        let _ = auto_value.unwrap_value();
    }

    #[test]
    fn db_field_value_expect() {
        let value = DbFieldValue::Value(42.into());
        assert_eq!(value.expect_value("expected a value"), 42.into());
    }

    #[test]
    #[should_panic(expected = "expected a value")]
    fn db_field_value_expect_panic() {
        let auto_value = DbFieldValue::Auto;
        let _ = auto_value.expect_value("expected a value");
    }

    #[test]
    fn auto_serialize_fixed() {
        let auto = Auto::fixed(42i32);
        let serialized = serde_json::to_string(&auto).unwrap();
        assert_eq!(serialized, "42");
    }

    #[test]
    fn auto_serialize_auto() {
        let auto = Auto::<i32>::Auto;
        let value = serde_json::to_string(&auto);
        assert!(value.is_err());
    }

    #[test]
    fn auto_deserialize_fixed() {
        let deserialized: Auto<i32> = serde_json::from_str("42").unwrap();
        assert_eq!(deserialized, Auto::fixed(42));
    }

    #[test]
    fn auto_deserialize_auto() {
        let deserialized: std::result::Result<Auto<i32>, serde_json::Error> =
            serde_json::from_str("null");
        assert!(deserialized.is_err());
    }
}
