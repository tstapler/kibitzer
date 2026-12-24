package users

import "errors"

var ErrNotFound = errors.New("not found")

type User struct{ ID, Name string }

type Store interface {
	ListUsers() ([]*User, error)
	GetUser(id string) (*User, error)
}

type Service struct{ store Store }

func (s *Service) FindUser(id string) (*User, error) {
	return s.store.GetUser(id)
}
