package orders

import (
	"errors"
	"fmt"
)

type Repo interface {
	Load(id string) (Order, error)
	Save(o Order) error
}

type Order struct {
	ID    string
	State string
}

type Service struct {
	repo Repo
	bill func(Order) error
	ship func(Order) error
}

func (s *Service) Cancel(id string) error {
	o, err := s.repo.Load(id)
	if err != nil {
		return fmt.Errorf("cancel %s: load: %w", id, err)
	}
	if o.State == "shipped" {
		return errors.New("already shipped")
	}
	o.State = "cancelled"
	return s.repo.Save(o)
}

func (s *Service) Fulfil(id string) error {
	o, err := s.repo.Load(id)
	if err != nil {
		return fmt.Errorf("fulfil %s: load: %w", id, err)
	}
	if err := s.bill(o); err != nil {
		return fmt.Errorf("fulfil %s: bill: %w", id, err)
	}
	if err := s.ship(o); err != nil {
		return fmt.Errorf("fulfil %s: ship: %w", id, err)
	}
	o.State = "shipped"
	if err := s.repo.Save(o); err != nil {
		return fmt.Errorf("fulfil %s: save: %w", id, err)
	}
	return nil
}
