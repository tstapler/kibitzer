package org

type Person struct {
	First, Last string
	Age         int
}

func (p Person) Full() string { return p.First + " " + p.Last }
func (p Person) Adult() bool  { return p.Age >= 18 }
