package cache

import "sync"

type Cache struct {
	mu sync.Mutex
	m  map[string]string
}

// Get returns the cached value and whether key was present.
func (c *Cache) Get(key string) (string, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	v, ok := c.m[key]
	return v, ok
}
