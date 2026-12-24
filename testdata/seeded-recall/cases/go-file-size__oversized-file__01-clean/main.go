package backoffice

import (
	"fmt"
	"sort"
	"strings"
)

// Invoice models a invoice record kept by the back office.
type Invoice struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewInvoice(id int, label string) *Invoice {
	return &Invoice{ID: id, Label: label}
}

func (r *Invoice) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("invoice: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("invoice %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("invoice %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("invoice %d: negative price", r.ID)
	}
	return nil
}

func (r *Invoice) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Invoice) Describe() string {
	return fmt.Sprintf("invoice #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortInvoicesByLabel(rs []*Invoice) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterInvoicesByTag(rs []*Invoice, tag string) []*Invoice {
	var out []*Invoice
	for _, r := range rs {
		for _, t := range r.Tags {
			if t == tag {
				out = append(out, r)
				break
			}
		}
	}
	return out
}

// Shipment models a shipment record kept by the back office.
type Shipment struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewShipment(id int, label string) *Shipment {
	return &Shipment{ID: id, Label: label}
}

func (r *Shipment) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("shipment: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("shipment %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("shipment %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("shipment %d: negative price", r.ID)
	}
	return nil
}

func (r *Shipment) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Shipment) Describe() string {
	return fmt.Sprintf("shipment #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortShipmentsByLabel(rs []*Shipment) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterShipmentsByTag(rs []*Shipment, tag string) []*Shipment {
	var out []*Shipment
	for _, r := range rs {
		for _, t := range r.Tags {
			if t == tag {
				out = append(out, r)
				break
			}
		}
	}
	return out
}
