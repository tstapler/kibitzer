package io2

type Reader interface {
	Read(p []byte) (int, error)
}

type Source interface {
	Reader
}

type file struct{}

func (file) Read(p []byte) (int, error) { return 0, nil }

func Open() Source { return file{} }

func Slurp(s Source) int { n, _ := s.Read(make([]byte, 8)); return n }
