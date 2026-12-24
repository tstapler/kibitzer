package lib

type Catalog struct {
	titles, authors, isbns []string
	copies                 map[string]int
}

func (c *Catalog) Add(t, a, i string) {
	c.titles = append(c.titles, t)
	c.authors = append(c.authors, a)
	c.isbns = append(c.isbns, i)
	c.copies[i]++
}

func (c *Catalog) Find(a string) []string {
	var o []string
	for i, x := range c.authors {
		if x == a {
			o = append(o, c.titles[i])
		}
	}
	return o
}

func (c *Catalog) Available(i string) bool { return c.copies[i] > 0 }
