package feed

import "time"

type Entry struct {
	ID        int
	CreatedAt time.Time
	Author    string
}
