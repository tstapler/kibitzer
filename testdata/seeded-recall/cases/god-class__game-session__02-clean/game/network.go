package game

type Network struct {
	peers        []string
	latency, seq int
}

func (n *Network) Join(p string) { n.peers = append(n.peers, p) }
func (n *Network) Ping(ms int)   { n.latency = ms }
func (n *Network) NextSeq() int  { n.seq++; return n.seq }
func (n *Network) Lagging() bool { return n.latency > 150 }
