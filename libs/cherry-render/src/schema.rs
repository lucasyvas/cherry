// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Database schema definitions, as produced by the library's introspection.

use serde::{Deserialize, Serialize};

/// A column within a [`Table`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    /// Column name.
    pub name: String,
    /// Native data type, e.g. `"text"` or `"numeric"`.
    pub data_type: String,
}

/// A foreign key: a column of this table referencing a column elsewhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignKey {
    /// The referencing column (in this table).
    pub column: String,
    /// The referenced table.
    pub references_table: String,
    /// The referenced column.
    pub references_column: String,
}

/// A database table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    /// Table name.
    pub name: String,
    /// Columns, in ordinal order.
    pub columns: Vec<Column>,
    /// Foreign key references to other tables.
    #[serde(default)]
    pub foreign_keys: Vec<ForeignKey>,
}

/// A database schema, typically introspected from Postgres.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbSchema {
    tables: Vec<Table>,
}

impl DbSchema {
    /// Build a schema from the given tables.
    pub(crate) fn new(tables: Vec<Table>) -> Self {
        Self { tables }
    }
}
