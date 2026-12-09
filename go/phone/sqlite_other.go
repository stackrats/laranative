//go:build !android && !ios

package phone

import (
	"slices"

	"go.laravel.com/db"
	"go.laravel.com/db/sqlite"
)

// withSQLite gives the application Laravel's SQLite driver for sqlite: URLs, which the server
// build may not have registered.
func withSQLite(drivers []db.Driver) []db.Driver {
	if slices.Contains(drivers, sqlite.Driver) {
		return drivers
	}
	return append(drivers, sqlite.Driver)
}
