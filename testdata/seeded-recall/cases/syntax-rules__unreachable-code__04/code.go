package batch

import "fmt"

func Sum(items []int, limit int) (int, []string) {
	total := 0
	var notes []string
	for i, v := range items {
		if v < 0 {
			notes = append(notes, fmt.Sprintf("skip %d", i))
			continue
			total -= v
		}
		if total+v > limit {
			notes = append(notes, "limit reached")
			break
			total = limit
		}
		total += v
	}
	return total, notes
}
