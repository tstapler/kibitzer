package chart

import (
	"fmt"
	"strings"
)

type Series struct {
	Values []float64
	Labels []string
}

type Style struct {
	Width, Height int
	Title         string
	ShowAxis      bool
}

func Bars(s Series, st Style) string {
	var sb strings.Builder
	sb.WriteString(st.Title + "\n")
	max := 0.0
	for _, v := range s.Values {
		if v > max {
			max = v
		}
	}
	for i, v := range s.Values {
		n := 0
		if max > 0 {
			n = int(v / max * float64(st.Width))
		}
		fmt.Fprintf(&sb, "%-8s|%s\n", s.Labels[i], strings.Repeat("#", n))
	}
	if st.ShowAxis {
		sb.WriteString(strings.Repeat("-", st.Width+9) + "\n")
	}
	return sb.String()
}
