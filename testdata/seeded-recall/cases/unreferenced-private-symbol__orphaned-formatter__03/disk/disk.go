package disk

import "fmt"

func Report(used, total int64) string {
	return fmt.Sprintf("%s/%s (%d%%)", human(used), human(total), pct(used, total))
}

func human(n int64) string { return fmt.Sprintf("%dK", n/1024) }

func pct(a, b int64) int64 { return a * 100 / b }

func formatBytes(n int64) string {
	units := []string{"B", "KB", "MB", "GB"}
	i := 0
	f := float64(n)
	for f >= 1024 && i < len(units)-1 {
		f /= 1024
		i++
	}
	return fmt.Sprintf("%.1f%s", f, units[i])
}
