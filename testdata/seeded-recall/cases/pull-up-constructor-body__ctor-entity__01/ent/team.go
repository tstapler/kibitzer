package ent

import "time"

type Team struct {
	Entity
	Size int
}

func NewTeam(id string, size int) *Team {
	t := &Team{Size: size}
	t.ID = id
	t.CreatedAt = time.Now()
	t.Version = 1
	return t
}
