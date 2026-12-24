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
	users, err := s.store.ListUsers()
	if err != nil {
		return nil, err
	}
	for _, u := range users {
		if u.ID == id {
			return u, nil
		}
	}
	return nil, ErrNotFound
}
