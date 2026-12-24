package ui

import (
	"fmt"
)

type Variant interface {
	Label() string
}

type Click struct{ X, Y int }
type KeyPress struct{ Key rune }
type Scroll struct{ Delta int }
type Resize struct{ W, H int }
type Focus struct{ Target string }
type Blur struct{ Target string }
type Drag struct{ From, To string }
type Drop struct{ Target string }
type Hover struct{ Target string }
type Close struct{ Code int }

func (n Click) Label() string {
	return fmt.Sprintf("click at %d,%d", n.X, n.Y)
}

func (n KeyPress) Label() string {
	return fmt.Sprintf("key %c", n.Key)
}

func (n Scroll) Label() string {
	return fmt.Sprintf("scroll %d", n.Delta)
}

func (n Resize) Label() string {
	return fmt.Sprintf("resize %dx%d", n.W, n.H)
}

func (n Focus) Label() string {
	return "focus " + n.Target
}

func (n Blur) Label() string {
	return "blur " + n.Target
}

func (n Drag) Label() string {
	return n.From + " -> " + n.To
}

func (n Drop) Label() string {
	return "drop on " + n.Target
}

func (n Hover) Label() string {
	return "hover " + n.Target
}

func (n Close) Label() string {
	return fmt.Sprintf("close (%d)", n.Code)
}

func Apply(v Variant) string {
	return v.Label()
}
