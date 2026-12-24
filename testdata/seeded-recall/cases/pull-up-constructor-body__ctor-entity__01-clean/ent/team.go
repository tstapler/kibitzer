package ent

type Team struct {
	Entity
	Size int
}

func NewTeam(id string, size int) *Team { return &Team{Entity: newEntity(id), Size: size} }
