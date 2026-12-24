package svcs

import "fmt"

type Service struct {
	Name string
	Port int
}

type Registry interface {
	ListServices() ([]Service, error)
	Service(name string) (Service, error)
}

func PortFor(r Registry, name string) (int, error) {
	s, err := r.Service(name)
	if err != nil {
		return 0, fmt.Errorf("lookup %s: %w", name, err)
	}
	return s.Port, nil
}
