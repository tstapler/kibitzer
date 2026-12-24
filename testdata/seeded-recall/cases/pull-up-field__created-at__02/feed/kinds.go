package feed

import "time"

type Post struct {
	Entry
	CreatedAt time.Time
	Author    string
	Title     string
}

type Comment struct {
	Entry
	CreatedAt time.Time
	Author    string
	Body      string
}

type Reaction struct {
	Entry
	CreatedAt time.Time
	Author    string
	Emoji     string
}

func Age(c *Comment, now time.Time) time.Duration { return now.Sub(c.CreatedAt) }
