package ent

import "time"

type User struct {
	Entity
	Email string
}

func NewUser(id, email string) *User {
	u := &User{Email: email}
	u.ID = id
	u.CreatedAt = time.Now()
	u.Version = 1
	return u
}
