package timefmt

import (
	"fmt"
	"strconv"
	"strings"
	"time"
)

func ParseWindow(spec string, min, max time.Duration) (time.Duration, string, error) {
	spec = strings.TrimSpace(strings.ToLower(spec))
	if spec == "" {
		return 0, "", fmt.Errorf("empty window")
	}
	var total time.Duration
	num := ""
	for _, r := range spec {
		switch {
		case r >= '0' && r <= '9':
			num += string(r)
		case r == 'd' || r == 'h' || r == 'm' || r == 's':
			if num == "" {
				return 0, "", fmt.Errorf("unit %q without number", r)
			}
			n, err := strconv.Atoi(num)
			if err != nil {
				return 0, "", err
			}
			num = ""
			switch r {
			case 'd':
				total += time.Duration(n) * 24 * time.Hour
			case 'h':
				total += time.Duration(n) * time.Hour
			case 'm':
				total += time.Duration(n) * time.Minute
			case 's':
				total += time.Duration(n) * time.Second
			}
		default:
			return 0, "", fmt.Errorf("unexpected %q", r)
		}
	}
	if num != "" {
		return 0, "", fmt.Errorf("trailing number %s needs a unit", num)
	}
	if total < min || total > max {
		return 0, "", fmt.Errorf("window %s outside [%s, %s]", total, min, max)
	}
	days := int(total.Hours()) / 24
	hours := int(total.Hours()) % 24
	label := fmt.Sprintf("%dd %dh", days, hours)
	if days == 0 {
		label = fmt.Sprintf("%dh %dm", hours, int(total.Minutes())%60)
	}
	return total, label, nil
}
