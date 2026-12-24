package cluster

import (
	"errors"
	"strings"
)

type Node struct {
	Host    string
	Healthy bool
}

type API struct{}

func (API) ListNodes() ([]Node, error)       { return nil, nil }
func (API) GetNode(host string) (Node, error) { return Node{}, nil }

func IsHealthy(api API, host string) (bool, error) {
	nodes, err := api.ListNodes()
	if err != nil {
		return false, err
	}
	for _, n := range nodes {
		if strings.EqualFold(n.Host, host) {
			return n.Healthy, nil
		}
	}
	return false, errors.New("no such node")
}
