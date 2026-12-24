package walk

type Node struct {
	Name     string
	Hidden   bool
	Children []*Node
	Size     int
}

func LargeVisible(n *Node, min int, out *[]string) {
	if n == nil {
		return
	}
	for _, c := range n.Children {
		if c.Hidden {
			continue
		}
		if c.Size >= min && len(c.Children) == 0 {
			*out = append(*out, c.Name)
		}
		LargeVisible(c, min, out)
	}
}
