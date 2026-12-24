package cache

import (
	"fmt"
	"time"
)

type Backend interface {
	Get(key string) ([]byte, error)
	Put(key string, v []byte, ttl time.Duration) error
}

type Cache struct {
	be  Backend
	ttl time.Duration
}

func (c *Cache) Fetch(key string, build func() ([]byte, error)) ([]byte, error) {
	if v, err := c.be.Get(key); err == nil {
		return v, nil
	}
	v, err := build()
	if err != nil {
		return nil, fmt.Errorf("build %q: %w", key, err)
	}
	if err := c.be.Put(key, v, c.ttl); err != nil {
		return nil, fmt.Errorf("store %q: %w", key, err)
	}
	return v, nil
}

func (c *Cache) Warm(keys []string, build func(string) ([]byte, error)) error {
	for _, k := range keys {
		v, err := build(k)
		if err != nil {
			return fmt.Errorf("warm build %q: %w", k, err)
		}
		if err := c.be.Put(k, v, c.ttl); err != nil {
			return fmt.Errorf("warm %q: %w", k, err)
		}
	}
	return nil
}
