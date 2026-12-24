package app

import "m/store"

func Run() int {
	s := store.New()
	s.Put("a", "b")
	return s.Len()
}
