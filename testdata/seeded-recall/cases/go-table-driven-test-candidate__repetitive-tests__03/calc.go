package calc

import (
	"fmt"
	"strconv"
	"strings"
)

func ParseSeconds(s string) (int, error) {
	switch {
	case strings.HasSuffix(s, "m"):
		n, err := strconv.Atoi(strings.TrimSuffix(s, "m"))
		return n * 60, err
	case strings.HasSuffix(s, "s"):
		return strconv.Atoi(strings.TrimSuffix(s, "s"))
	}
	return 0, fmt.Errorf("bad duration %q", s)
}
