package feed

import (
	"sort"
	"time"
)

type Post struct {
	Title string
	At    time.Time
}

func Sorted(posts []Post, newestFirst bool) []Post {
	out := append([]Post(nil), posts...)
	sort.Slice(out, func(i, j int) bool {
		if newestFirst {
			return out[i].At.After(out[j].At)
		}
		return out[i].At.Before(out[j].At)
	})
	return out
}
