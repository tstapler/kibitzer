package ent

import "time"

type Entity struct {
	ID        string
	CreatedAt time.Time
	Version   int
}

func newEntity(id string) Entity { return Entity{ID: id, CreatedAt: time.Now(), Version: 1} }
