package disk

import "fmt"

func Report(used, total int64) string {
	return fmt.Sprintf("%s/%s (%d%%)", human(used), human(total), pct(used, total))
}

func human(n int64) string { return fmt.Sprintf("%dK", n/1024) }

func pct(a, b int64) int64 { return a * 100 / b }
