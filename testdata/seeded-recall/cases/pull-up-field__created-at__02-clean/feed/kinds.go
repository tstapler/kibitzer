package feed

import "time"

type Post struct {
	Entry
	Title string
}

type Comment struct {
	Entry
	Body string
}

type Reaction struct {
	Entry
	Emoji string
}

func Age(c *Comment, now time.Time) time.Duration { return now.Sub(c.CreatedAt) }
