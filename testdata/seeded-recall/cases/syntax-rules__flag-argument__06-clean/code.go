package feed

import (
	"sort"
	"time"
)

type Post struct {
	Title string
	At    time.Time
}

func sortedBy(posts []Post, less func(a, b Post) bool) []Post {
	out := append([]Post(nil), posts...)
	sort.Slice(out, func(i, j int) bool { return less(out[i], out[j]) })
	return out
}

func NewestFirst(posts []Post) []Post {
	return sortedBy(posts, func(a, b Post) bool { return a.At.After(b.At) })
}

func OldestFirst(posts []Post) []Post {
	return sortedBy(posts, func(a, b Post) bool { return a.At.Before(b.At) })
}
