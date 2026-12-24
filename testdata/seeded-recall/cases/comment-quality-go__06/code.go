package cache

import "sync"

type Cache struct {
	mu sync.Mutex
	m  map[string]string
}

// Get simply gets the value for the key from the cache map and then just returns it
// along with a boolean that says whether it was found or not.
func (c *Cache) Get(key string) (string, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	v, ok := c.m[key]
	return v, ok
}
