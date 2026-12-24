package tree

type Node struct {
	Val      int
	Children []*Node
}

func (n *Node) Sum() int {
	t := n.Val
	for _, c := range n.Children {
		t += c.Sum()
	}
	return t
}

func (n *Node) Depth() int {
	m := 0
	for _, c := range n.Children {
		if x := c.Depth(); x > m {
			m = x
		}
	}
	return m + 1
}
