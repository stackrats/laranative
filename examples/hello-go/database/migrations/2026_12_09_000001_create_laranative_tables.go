package migrations

import (
	"context"

	"laranative.com/go/account"
	"laranative.com/go/push"
	"laranative.com/go/tables"
)

// createLaranativeTables makes LaraNative's own: devices' tokens, for phones signed in to the
// server, and their push tokens; and, on the phone, where each synced table's up to.
func createLaranativeTables(ctx context.Context) error {
	if err := account.Migrate(ctx); err != nil {
		return err
	}
	if err := push.Migrate(ctx); err != nil {
		return err
	}
	return tables.Migrate(ctx)
}
