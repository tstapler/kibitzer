package store

type Entity struct {
	ID   int
	Data []byte
}

func (e *Entity) Key() string { return string(rune('a' + e.ID%26)) }
func (e *Entity) Checksum() byte {
	var c byte
	for _, b := range e.Data {
		c ^= b
	}
	return c
}
