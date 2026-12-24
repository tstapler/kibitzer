package timefmt

import (
	"fmt"
	"strconv"
	"strings"
	"time"
)

var unitSize = map[rune]time.Duration{
	'd': 24 * time.Hour,
	'h': time.Hour,
	'm': time.Minute,
	's': time.Second,
}

func ParseWindow(spec string, min, max time.Duration) (time.Duration, string, error) {
	total, err := parseDuration(strings.TrimSpace(strings.ToLower(spec)))
	if err != nil {
		return 0, "", err
	}
	if total < min || total > max {
		return 0, "", fmt.Errorf("window %s outside [%s, %s]", total, min, max)
	}
	return total, humanize(total), nil
}

func parseDuration(spec string) (time.Duration, error) {
	if spec == "" {
		return 0, fmt.Errorf("empty window")
	}
	var total time.Duration
	num := ""
	for _, r := range spec {
		size, isUnit := unitSize[r]
		switch {
		case r >= '0' && r <= '9':
			num += string(r)
		case isUnit && num != "":
			n, _ := strconv.Atoi(num)
			total += time.Duration(n) * size
			num = ""
		case isUnit:
			return 0, fmt.Errorf("unit %q without number", r)
		default:
			return 0, fmt.Errorf("unexpected %q", r)
		}
	}
	if num != "" {
		return 0, fmt.Errorf("trailing number %s needs a unit", num)
	}
	return total, nil
}

func humanize(d time.Duration) string {
	days, hours := int(d.Hours())/24, int(d.Hours())%24
	if days == 0 {
		return fmt.Sprintf("%dh %dm", hours, int(d.Minutes())%60)
	}
	return fmt.Sprintf("%dd %dh", days, hours)
}
