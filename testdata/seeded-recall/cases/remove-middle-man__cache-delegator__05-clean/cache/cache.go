package cache

type Cache struct{ data map[int]string }

func New() *Cache                          { return &Cache{data: map[int]string{}} }
func (c *Cache) Get(id int) (string, bool) { v, ok := c.data[id]; return v, ok }
func (c *Cache) Set(id int, v string)      { c.data[id] = v }
func (c *Cache) Evict(id int)              { delete(c.data, id) }
