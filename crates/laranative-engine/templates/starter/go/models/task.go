package models

import (
	"context"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/model"
)

// Task is a task, kept on the user's phones and the app's server, in step through
// laranative.com/go/tables: known everywhere by its UUID, and deleted by setting DeletedAt.
type Task struct {
	ID    int64  `json:"id"`
	UUID  string `json:"uuid" db:"uuid"`
	Title string `json:"title"`
	Done  bool   `json:"done"`
	// UserID is whose it is, on the server.
	UserID *int64 `json:"user_id"`
	// SyncedAt is when the server took it, on the server.
	SyncedAt  *int64     `json:"synced_at"`
	DeletedAt *time.Time `json:"deleted_at"`
	CreatedAt time.Time  `json:"created_at"`
	UpdatedAt time.Time  `json:"updated_at"`
}

// phonesTasks are the phone's own tasks, which its screens show: on the server, where every task
// is someone's (user_id), the screens show none of them.
func phonesTasks() *model.Builder[Task] {
	return model.Query[Task]().WhereNull("user_id")
}

// ListedTasks are the tasks there are, not deleted: those to do first, then the newest.
func ListedTasks(ctx context.Context) ([]Task, error) {
	return phonesTasks().WhereNull("deleted_at").OrderBy("done").Latest("created_at").Get(ctx)
}

// TaskByUUID is the task known as uuid, if there is one.
func TaskByUUID(ctx context.Context, uuid string) (Task, bool, error) {
	task, err := phonesTasks().WhereEq("uuid", uuid).First(ctx)
	if db.IsNotFound(err) {
		return Task{}, false, nil
	}
	return task, err == nil, err
}
