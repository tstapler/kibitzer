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

// Supplier models a supplier record kept by the back office.
type Supplier struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewSupplier(id int, label string) *Supplier {
	return &Supplier{ID: id, Label: label}
}

func (r *Supplier) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("supplier: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("supplier %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("supplier %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("supplier %d: negative price", r.ID)
	}
	return nil
}

func (r *Supplier) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Supplier) Describe() string {
	return fmt.Sprintf("supplier #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortSuppliersByLabel(rs []*Supplier) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterSuppliersByTag(rs []*Supplier, tag string) []*Supplier {
	var out []*Supplier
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

// Warehouse models a warehouse record kept by the back office.
type Warehouse struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewWarehouse(id int, label string) *Warehouse {
	return &Warehouse{ID: id, Label: label}
}

func (r *Warehouse) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("warehouse: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("warehouse %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("warehouse %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("warehouse %d: negative price", r.ID)
	}
	return nil
}

func (r *Warehouse) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Warehouse) Describe() string {
	return fmt.Sprintf("warehouse #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortWarehousesByLabel(rs []*Warehouse) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterWarehousesByTag(rs []*Warehouse, tag string) []*Warehouse {
	var out []*Warehouse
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

// Customer models a customer record kept by the back office.
type Customer struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewCustomer(id int, label string) *Customer {
	return &Customer{ID: id, Label: label}
}

func (r *Customer) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("customer: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("customer %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("customer %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("customer %d: negative price", r.ID)
	}
	return nil
}

func (r *Customer) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Customer) Describe() string {
	return fmt.Sprintf("customer #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortCustomersByLabel(rs []*Customer) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterCustomersByTag(rs []*Customer, tag string) []*Customer {
	var out []*Customer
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

// Ticket models a ticket record kept by the back office.
type Ticket struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewTicket(id int, label string) *Ticket {
	return &Ticket{ID: id, Label: label}
}

func (r *Ticket) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("ticket: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("ticket %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("ticket %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("ticket %d: negative price", r.ID)
	}
	return nil
}

func (r *Ticket) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Ticket) Describe() string {
	return fmt.Sprintf("ticket #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortTicketsByLabel(rs []*Ticket) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterTicketsByTag(rs []*Ticket, tag string) []*Ticket {
	var out []*Ticket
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

// Payment models a payment record kept by the back office.
type Payment struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewPayment(id int, label string) *Payment {
	return &Payment{ID: id, Label: label}
}

func (r *Payment) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("payment: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("payment %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("payment %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("payment %d: negative price", r.ID)
	}
	return nil
}

func (r *Payment) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Payment) Describe() string {
	return fmt.Sprintf("payment #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortPaymentsByLabel(rs []*Payment) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterPaymentsByTag(rs []*Payment, tag string) []*Payment {
	var out []*Payment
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

// Refund models a refund record kept by the back office.
type Refund struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewRefund(id int, label string) *Refund {
	return &Refund{ID: id, Label: label}
}

func (r *Refund) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("refund: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("refund %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("refund %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("refund %d: negative price", r.ID)
	}
	return nil
}

func (r *Refund) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Refund) Describe() string {
	return fmt.Sprintf("refund #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortRefundsByLabel(rs []*Refund) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterRefundsByTag(rs []*Refund, tag string) []*Refund {
	var out []*Refund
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

// Coupon models a coupon record kept by the back office.
type Coupon struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewCoupon(id int, label string) *Coupon {
	return &Coupon{ID: id, Label: label}
}

func (r *Coupon) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("coupon: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("coupon %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("coupon %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("coupon %d: negative price", r.ID)
	}
	return nil
}

func (r *Coupon) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Coupon) Describe() string {
	return fmt.Sprintf("coupon #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortCouponsByLabel(rs []*Coupon) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterCouponsByTag(rs []*Coupon, tag string) []*Coupon {
	var out []*Coupon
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

// Campaign models a campaign record kept by the back office.
type Campaign struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewCampaign(id int, label string) *Campaign {
	return &Campaign{ID: id, Label: label}
}

func (r *Campaign) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("campaign: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("campaign %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("campaign %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("campaign %d: negative price", r.ID)
	}
	return nil
}

func (r *Campaign) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Campaign) Describe() string {
	return fmt.Sprintf("campaign #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortCampaignsByLabel(rs []*Campaign) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterCampaignsByTag(rs []*Campaign, tag string) []*Campaign {
	var out []*Campaign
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

// Employee models a employee record kept by the back office.
type Employee struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewEmployee(id int, label string) *Employee {
	return &Employee{ID: id, Label: label}
}

func (r *Employee) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("employee: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("employee %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("employee %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("employee %d: negative price", r.ID)
	}
	return nil
}

func (r *Employee) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Employee) Describe() string {
	return fmt.Sprintf("employee #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortEmployeesByLabel(rs []*Employee) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterEmployeesByTag(rs []*Employee, tag string) []*Employee {
	var out []*Employee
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

// Contract models a contract record kept by the back office.
type Contract struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewContract(id int, label string) *Contract {
	return &Contract{ID: id, Label: label}
}

func (r *Contract) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("contract: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("contract %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("contract %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("contract %d: negative price", r.ID)
	}
	return nil
}

func (r *Contract) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Contract) Describe() string {
	return fmt.Sprintf("contract #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortContractsByLabel(rs []*Contract) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterContractsByTag(rs []*Contract, tag string) []*Contract {
	var out []*Contract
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

// Vendor models a vendor record kept by the back office.
type Vendor struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewVendor(id int, label string) *Vendor {
	return &Vendor{ID: id, Label: label}
}

func (r *Vendor) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("vendor: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("vendor %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("vendor %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("vendor %d: negative price", r.ID)
	}
	return nil
}

func (r *Vendor) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Vendor) Describe() string {
	return fmt.Sprintf("vendor #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortVendorsByLabel(rs []*Vendor) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterVendorsByTag(rs []*Vendor, tag string) []*Vendor {
	var out []*Vendor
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

// Project models a project record kept by the back office.
type Project struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewProject(id int, label string) *Project {
	return &Project{ID: id, Label: label}
}

func (r *Project) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("project: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("project %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("project %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("project %d: negative price", r.ID)
	}
	return nil
}

func (r *Project) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Project) Describe() string {
	return fmt.Sprintf("project #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortProjectsByLabel(rs []*Project) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterProjectsByTag(rs []*Project, tag string) []*Project {
	var out []*Project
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

// Milestone models a milestone record kept by the back office.
type Milestone struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewMilestone(id int, label string) *Milestone {
	return &Milestone{ID: id, Label: label}
}

func (r *Milestone) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("milestone: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("milestone %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("milestone %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("milestone %d: negative price", r.ID)
	}
	return nil
}

func (r *Milestone) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Milestone) Describe() string {
	return fmt.Sprintf("milestone #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortMilestonesByLabel(rs []*Milestone) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterMilestonesByTag(rs []*Milestone, tag string) []*Milestone {
	var out []*Milestone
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

// Budget models a budget record kept by the back office.
type Budget struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewBudget(id int, label string) *Budget {
	return &Budget{ID: id, Label: label}
}

func (r *Budget) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("budget: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("budget %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("budget %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("budget %d: negative price", r.ID)
	}
	return nil
}

func (r *Budget) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Budget) Describe() string {
	return fmt.Sprintf("budget #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortBudgetsByLabel(rs []*Budget) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterBudgetsByTag(rs []*Budget, tag string) []*Budget {
	var out []*Budget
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

// Asset models a asset record kept by the back office.
type Asset struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewAsset(id int, label string) *Asset {
	return &Asset{ID: id, Label: label}
}

func (r *Asset) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("asset: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("asset %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("asset %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("asset %d: negative price", r.ID)
	}
	return nil
}

func (r *Asset) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Asset) Describe() string {
	return fmt.Sprintf("asset #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortAssetsByLabel(rs []*Asset) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterAssetsByTag(rs []*Asset, tag string) []*Asset {
	var out []*Asset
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

// License models a license record kept by the back office.
type License struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewLicense(id int, label string) *License {
	return &License{ID: id, Label: label}
}

func (r *License) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("license: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("license %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("license %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("license %d: negative price", r.ID)
	}
	return nil
}

func (r *License) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *License) Describe() string {
	return fmt.Sprintf("license #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortLicensesByLabel(rs []*License) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterLicensesByTag(rs []*License, tag string) []*License {
	var out []*License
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

// Device models a device record kept by the back office.
type Device struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewDevice(id int, label string) *Device {
	return &Device{ID: id, Label: label}
}

func (r *Device) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("device: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("device %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("device %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("device %d: negative price", r.ID)
	}
	return nil
}

func (r *Device) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Device) Describe() string {
	return fmt.Sprintf("device #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortDevicesByLabel(rs []*Device) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterDevicesByTag(rs []*Device, tag string) []*Device {
	var out []*Device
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

// Sensor models a sensor record kept by the back office.
type Sensor struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewSensor(id int, label string) *Sensor {
	return &Sensor{ID: id, Label: label}
}

func (r *Sensor) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("sensor: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("sensor %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("sensor %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("sensor %d: negative price", r.ID)
	}
	return nil
}

func (r *Sensor) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Sensor) Describe() string {
	return fmt.Sprintf("sensor #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortSensorsByLabel(rs []*Sensor) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterSensorsByTag(rs []*Sensor, tag string) []*Sensor {
	var out []*Sensor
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

// Gateway models a gateway record kept by the back office.
type Gateway struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewGateway(id int, label string) *Gateway {
	return &Gateway{ID: id, Label: label}
}

func (r *Gateway) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("gateway: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("gateway %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("gateway %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("gateway %d: negative price", r.ID)
	}
	return nil
}

func (r *Gateway) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Gateway) Describe() string {
	return fmt.Sprintf("gateway #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortGatewaysByLabel(rs []*Gateway) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterGatewaysByTag(rs []*Gateway, tag string) []*Gateway {
	var out []*Gateway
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

// Firmware models a firmware record kept by the back office.
type Firmware struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewFirmware(id int, label string) *Firmware {
	return &Firmware{ID: id, Label: label}
}

func (r *Firmware) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("firmware: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("firmware %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("firmware %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("firmware %d: negative price", r.ID)
	}
	return nil
}

func (r *Firmware) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Firmware) Describe() string {
	return fmt.Sprintf("firmware #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortFirmwaresByLabel(rs []*Firmware) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterFirmwaresByTag(rs []*Firmware, tag string) []*Firmware {
	var out []*Firmware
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

// Session models a session record kept by the back office.
type Session struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewSession(id int, label string) *Session {
	return &Session{ID: id, Label: label}
}

func (r *Session) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("session: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("session %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("session %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("session %d: negative price", r.ID)
	}
	return nil
}

func (r *Session) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Session) Describe() string {
	return fmt.Sprintf("session #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortSessionsByLabel(rs []*Session) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterSessionsByTag(rs []*Session, tag string) []*Session {
	var out []*Session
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

// Device2 models a device2 record kept by the back office.
type Device2 struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewDevice2(id int, label string) *Device2 {
	return &Device2{ID: id, Label: label}
}

func (r *Device2) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("device2: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("device2 %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("device2 %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("device2 %d: negative price", r.ID)
	}
	return nil
}

func (r *Device2) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Device2) Describe() string {
	return fmt.Sprintf("device2 #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortDevice2sByLabel(rs []*Device2) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterDevice2sByTag(rs []*Device2, tag string) []*Device2 {
	var out []*Device2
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

// Booking models a booking record kept by the back office.
type Booking struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewBooking(id int, label string) *Booking {
	return &Booking{ID: id, Label: label}
}

func (r *Booking) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("booking: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("booking %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("booking %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("booking %d: negative price", r.ID)
	}
	return nil
}

func (r *Booking) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Booking) Describe() string {
	return fmt.Sprintf("booking #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortBookingsByLabel(rs []*Booking) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterBookingsByTag(rs []*Booking, tag string) []*Booking {
	var out []*Booking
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

// Room models a room record kept by the back office.
type Room struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewRoom(id int, label string) *Room {
	return &Room{ID: id, Label: label}
}

func (r *Room) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("room: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("room %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("room %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("room %d: negative price", r.ID)
	}
	return nil
}

func (r *Room) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Room) Describe() string {
	return fmt.Sprintf("room #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortRoomsByLabel(rs []*Room) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterRoomsByTag(rs []*Room, tag string) []*Room {
	var out []*Room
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

// Guest models a guest record kept by the back office.
type Guest struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewGuest(id int, label string) *Guest {
	return &Guest{ID: id, Label: label}
}

func (r *Guest) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("guest: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("guest %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("guest %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("guest %d: negative price", r.ID)
	}
	return nil
}

func (r *Guest) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Guest) Describe() string {
	return fmt.Sprintf("guest #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortGuestsByLabel(rs []*Guest) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterGuestsByTag(rs []*Guest, tag string) []*Guest {
	var out []*Guest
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

// Menu models a menu record kept by the back office.
type Menu struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewMenu(id int, label string) *Menu {
	return &Menu{ID: id, Label: label}
}

func (r *Menu) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("menu: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("menu %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("menu %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("menu %d: negative price", r.ID)
	}
	return nil
}

func (r *Menu) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Menu) Describe() string {
	return fmt.Sprintf("menu #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortMenusByLabel(rs []*Menu) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterMenusByTag(rs []*Menu, tag string) []*Menu {
	var out []*Menu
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

// Recipe models a recipe record kept by the back office.
type Recipe struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewRecipe(id int, label string) *Recipe {
	return &Recipe{ID: id, Label: label}
}

func (r *Recipe) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("recipe: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("recipe %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("recipe %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("recipe %d: negative price", r.ID)
	}
	return nil
}

func (r *Recipe) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Recipe) Describe() string {
	return fmt.Sprintf("recipe #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortRecipesByLabel(rs []*Recipe) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterRecipesByTag(rs []*Recipe, tag string) []*Recipe {
	var out []*Recipe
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

// Ingredient models a ingredient record kept by the back office.
type Ingredient struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewIngredient(id int, label string) *Ingredient {
	return &Ingredient{ID: id, Label: label}
}

func (r *Ingredient) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("ingredient: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("ingredient %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("ingredient %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("ingredient %d: negative price", r.ID)
	}
	return nil
}

func (r *Ingredient) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Ingredient) Describe() string {
	return fmt.Sprintf("ingredient #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortIngredientsByLabel(rs []*Ingredient) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterIngredientsByTag(rs []*Ingredient, tag string) []*Ingredient {
	var out []*Ingredient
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
