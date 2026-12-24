package registry

import (
	"errors"
	"fmt"
)

type Owner struct{ Name, Team string }

type Registry struct{ owners map[string]Owner }

var ErrUnknown = errors.New("unknown owner")

func (r *Registry) Find(name string) (Owner, error) {
	o, ok := r.owners[name]
	if !ok {
		return Owner{}, fmt.Errorf("%w: %s", ErrUnknown, name)
	}
	return o, nil
}

func (r *Registry) Escalate(service, primary, backup string) (string, error) {
	p, err := r.Find(primary)
	if err != nil {
		return "", err
	}
	b, err := r.Find(backup)
	if err != nil {
		return "", err
	}
	return fmt.Sprintf("%s: page %s then %s (%s)", service, p.Name, b.Name, b.Team), nil
}
