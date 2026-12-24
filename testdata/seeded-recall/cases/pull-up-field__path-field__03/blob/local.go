package blob

type LocalStore struct {
	Store
	Prefix string
	Region string
	Dir    string
}

func (l *LocalStore) Key(k string) string { return l.Prefix + k }
