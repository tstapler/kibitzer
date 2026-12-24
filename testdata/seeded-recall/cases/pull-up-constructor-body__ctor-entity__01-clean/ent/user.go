package ent

type User struct {
	Entity
	Email string
}

func NewUser(id, email string) *User { return &User{Entity: newEntity(id), Email: email} }
