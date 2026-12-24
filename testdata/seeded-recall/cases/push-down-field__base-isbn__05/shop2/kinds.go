package shop2

type Book struct{ Product }
type Gadget struct{ Product }
type Shirt struct{ Product }

func (b *Book) Ref() string   { return "isbn:" + b.ISBN }
func (g *Gadget) Ref() string { return g.SKU }
func (s *Shirt) Ref() string  { return s.SKU }
