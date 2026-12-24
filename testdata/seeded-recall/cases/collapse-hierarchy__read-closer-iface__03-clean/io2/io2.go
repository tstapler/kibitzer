package io2

type Reader interface {
	Read(p []byte) (int, error)
}

type file struct{}

func (file) Read(p []byte) (int, error) { return 0, nil }

func Open() Reader { return file{} }

func Slurp(s Reader) int { n, _ := s.Read(make([]byte, 8)); return n }
