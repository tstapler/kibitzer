package blob

type Store struct {
	Name   string
	Prefix string
	Region string
}

func (s *Store) Key(k string) string { return s.Prefix + k }
