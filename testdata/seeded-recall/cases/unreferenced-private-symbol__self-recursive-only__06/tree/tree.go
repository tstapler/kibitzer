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

func walkDepth(n *Node, d int) int {
	m := d
	for _, c := range n.Children {
		if x := walkDepth(c, d+1); x > m {
			m = x
		}
	}
	return m
}
