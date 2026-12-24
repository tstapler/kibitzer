package ui

import (
	"fmt"
)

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

func Label(v any) string {
	switch n := v.(type) {
	case Click:
		return fmt.Sprintf("click at %d,%d", n.X, n.Y)
	case KeyPress:
		return fmt.Sprintf("key %c", n.Key)
	case Scroll:
		return fmt.Sprintf("scroll %d", n.Delta)
	case Resize:
		return fmt.Sprintf("resize %dx%d", n.W, n.H)
	case Focus:
		return "focus " + n.Target
	case Blur:
		return "blur " + n.Target
	case Drag:
		return n.From + " -> " + n.To
	case Drop:
		return "drop on " + n.Target
	case Hover:
		return "hover " + n.Target
	case Close:
		return fmt.Sprintf("close (%d)", n.Code)
	default:
		return "unknown"
	}
}
