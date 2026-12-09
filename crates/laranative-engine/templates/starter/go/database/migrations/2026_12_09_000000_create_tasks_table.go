package migrations

import (
	"context"

	"go.laravel.com/schema"
)

// createTasksTable makes each user's tasks, kept on their phones and synced through the server
// (laranative.com/go/tables): rows are known everywhere by their uuid, and deleted by setting
// deleted_at. The server's rows say whose they are (user_id), and when it took them (synced_at),
// which phones ask for what's changed since; the phone finds what it changed by updated_at.
func createTasksTable(ctx context.Context) error {
	return schema.Create(ctx, "tasks", func(table *schema.Blueprint) {
		table.ID()
		table.String("uuid").Unique()
		table.String("title")
		table.Boolean("done")
		table.BigInteger("user_id").Nullable().Index()
		table.BigInteger("synced_at").Nullable().Index()
		table.Timestamp("deleted_at").Nullable()
		table.Timestamps()
		table.Index("updated_at")
	})
}
