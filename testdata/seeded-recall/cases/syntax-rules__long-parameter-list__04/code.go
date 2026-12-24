package chart

import (
	"fmt"
	"strings"
)

func Bars(values []float64, labels []string, width, height int, title string, showAxis bool) string {
	var sb strings.Builder
	sb.WriteString(title + "\n")
	max := 0.0
	for _, v := range values {
		if v > max {
			max = v
		}
	}
	for i, v := range values {
		n := 0
		if max > 0 {
			n = int(v / max * float64(width))
		}
		fmt.Fprintf(&sb, "%-8s|%s\n", labels[i], strings.Repeat("#", n))
	}
	if showAxis {
		sb.WriteString(strings.Repeat("-", width+9) + "\n")
	}
	_ = height
	return sb.String()
}
