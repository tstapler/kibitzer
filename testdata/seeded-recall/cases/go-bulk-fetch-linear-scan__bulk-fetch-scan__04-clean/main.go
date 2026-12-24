package cluster

type Node struct {
	Host    string
	Healthy bool
}

type API struct{}

func (API) ListNodes() ([]Node, error)       { return nil, nil }
func (API) GetNode(host string) (Node, error) { return Node{}, nil }

func IsHealthy(api API, host string) (bool, error) {
	n, err := api.GetNode(host)
	if err != nil {
		return false, err
	}
	return n.Healthy, nil
}
