package migrations

import (
	"context"

	"laranative.com/go/account"
	"laranative.com/go/push"
	"laranative.com/go/tables"
)

// createLaranativeTables makes LaraNative's own tables: phones' tokens, on the server, and their
// push tokens; and, on the phone, where each synced table's up to. Made here, rather than as
// they're first needed, as MySQL needs.
func createLaranativeTables(ctx context.Context) error {
	if err := account.Migrate(ctx); err != nil {
		return err
	}
	if err := push.Migrate(ctx); err != nil {
		return err
	}
	return tables.Migrate(ctx)
}
