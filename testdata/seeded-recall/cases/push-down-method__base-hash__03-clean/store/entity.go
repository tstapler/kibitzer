package store

type Entity struct {
	ID   int
	Data []byte
}

func (e *Entity) Key() string { return string(rune('a' + e.ID%26)) }
