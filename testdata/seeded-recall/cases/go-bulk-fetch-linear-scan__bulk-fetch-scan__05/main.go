package svcs

import (
	"fmt"
	"slices"
)

type Service struct {
	Name string
	Port int
}

type Registry interface {
	ListServices() ([]Service, error)
	Service(name string) (Service, error)
}

func PortFor(r Registry, name string) (int, error) {
	list, err := r.ListServices()
	if err != nil {
		return 0, fmt.Errorf("list: %w", err)
	}
	i := slices.IndexFunc(list, func(s Service) bool { return s.Name == name })
	if i < 0 {
		return 0, fmt.Errorf("service %s missing", name)
	}
	return list[i].Port, nil
}
