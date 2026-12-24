package ent

import "time"

type Entity struct {
	ID        string
	CreatedAt time.Time
	Version   int
}
