package svc

import (
	"strings"

	"m/cache"
)

type Service struct{ c *cache.Cache }

func New() *Service { return &Service{c: cache.New()} }

func (s *Service) Get(id int) (string, bool) { return s.c.Get(id) }
func (s *Service) Set(id int, v string)      { s.c.Set(id, v) }
func (s *Service) Evict(id int)              { s.c.Evict(id) }

func (s *Service) Upper(id int) string {
	v, _ := s.c.Get(id)
	return strings.ToUpper(v)
}
