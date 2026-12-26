//go:build android || ios

package phone

import (
	"context"
	"database/sql"
	"database/sql/driver"
	"errors"
	"fmt"
	"net/url"
	"path/filepath"
	"slices"
	"strings"

	"github.com/mattn/go-sqlite3"
	"go.laravel.com/db"
)

// withSQLite gives the application a phone's SQLite driver for sqlite: URLs, in place of any
// other. Laravel's own is built on modernc.org/libc, whose x86_64 port makes system calls
// Android's seccomp filter doesn't allow apps (lstat, open, unlink...), which ends the app on
// emulators and x86_64 devices. This one is SQLite's C, through the phone's own C library, on
// Android and iOS alike.
func withSQLite(drivers []db.Driver) []db.Driver {
	kept := slices.DeleteFunc(slices.Clone(drivers), func(d db.Driver) bool {
		return slices.Contains(d.Schemes(), "sqlite")
	})
	return append(kept, phoneSQLite{})
}

// phoneSQLite opens sqlite: URLs as Laravel's driver does: foreign keys enforced, a
// five-second busy timeout, immediate write transactions, UTC times, and WAL for files. (Double-
// quoted names are only identifiers too: the build compiles SQLite with SQLITE_DQS=0.)
type phoneSQLite struct{}

func (phoneSQLite) Schemes() []string {
	return []string{"sqlite"}
}

func (phoneSQLite) Open(cfg db.Config) (*sql.DB, db.Dialect, error) {
	rest, ok := strings.CutPrefix(cfg.URL, "sqlite:")
	if !ok {
		return nil, 0, fmt.Errorf("phone sqlite: expected a sqlite: URL, got %q", cfg.URL)
	}
	rest = strings.TrimPrefix(rest, "//")
	path, _, _ := strings.Cut(rest, "?")
	memory := path == ":memory:"
	if !memory && !filepath.IsAbs(path) && cfg.BasePath != "" {
		path = filepath.Join(cfg.BasePath, path)
	}

	params := url.Values{}
	params.Set("_foreign_keys", "1")
	params.Set("_busy_timeout", "5000")
	params.Set("_txlock", "immediate")
	params.Set("_loc", "UTC")
	if !memory {
		params.Set("_journal_mode", "WAL")
	}
	pool := sql.OpenDB(cfg.WrapConnector(connector{dsn: "file:" + path + "?" + params.Encode()}))
	cfg.Apply(pool)
	if memory {
		// Each connection to :memory: is a database of its own...
		pool.SetMaxOpenConns(1)
		pool.SetMaxIdleConns(1)
		pool.SetConnMaxIdleTime(0)
		pool.SetConnMaxLifetime(0)
	}
	return pool, db.SQLite, nil
}

// Code returns "": SQLite's errors have no SQLSTATE.
func (phoneSQLite) Code(error) string { return "" }

// CommitRejected says whether a COMMIT that failed certainly didn't commit: it didn't, unless
// SQLite couldn't read or write the file.
func (phoneSQLite) CommitRejected(err error) bool {
	var sqliteErr sqlite3.Error
	return errors.As(err, &sqliteErr) && sqliteErr.Code != sqlite3.ErrIoErr
}

func (phoneSQLite) Failure(err error) db.Failure {
	var sqliteErr sqlite3.Error
	if !errors.As(err, &sqliteErr) {
		return db.OtherFailure
	}
	switch int(sqliteErr.ExtendedCode) {
	case 2067, 1555: // SQLITE_CONSTRAINT_UNIQUE, SQLITE_CONSTRAINT_PRIMARYKEY
		return db.UniqueViolation
	case 787: // SQLITE_CONSTRAINT_FOREIGNKEY
		return db.ForeignKeyViolation
	case 275: // SQLITE_CONSTRAINT_CHECK
		return db.CheckViolation
	case 5, 6, 517: // SQLITE_BUSY, SQLITE_LOCKED, SQLITE_BUSY_SNAPSHOT
		return db.LockTimeout
	}
	if sqliteErr.Code == sqlite3.ErrCantOpen {
		return db.ConnectionFailure
	}
	return db.OtherFailure
}

type connector struct {
	dsn string
}

func (c connector) Connect(context.Context) (driver.Conn, error) {
	return c.Driver().Open(c.dsn)
}

func (connector) Driver() driver.Driver {
	return &sqlite3.SQLiteDriver{}
}
