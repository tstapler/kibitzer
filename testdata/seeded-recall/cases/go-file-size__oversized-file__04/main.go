package registry

import (
	"fmt"
	"sort"
	"strings"
)

// Course models a course record kept by the back office.
type Course struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewCourse(id int, label string) *Course {
	return &Course{ID: id, Label: label}
}

func (r *Course) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("course: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("course %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("course %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("course %d: negative price", r.ID)
	}
	return nil
}

func (r *Course) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Course) Describe() string {
	return fmt.Sprintf("course #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortCoursesByLabel(rs []*Course) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterCoursesByTag(rs []*Course, tag string) []*Course {
	var out []*Course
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

// Lesson models a lesson record kept by the back office.
type Lesson struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewLesson(id int, label string) *Lesson {
	return &Lesson{ID: id, Label: label}
}

func (r *Lesson) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("lesson: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("lesson %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("lesson %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("lesson %d: negative price", r.ID)
	}
	return nil
}

func (r *Lesson) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Lesson) Describe() string {
	return fmt.Sprintf("lesson #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortLessonsByLabel(rs []*Lesson) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterLessonsByTag(rs []*Lesson, tag string) []*Lesson {
	var out []*Lesson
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

// Student models a student record kept by the back office.
type Student struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewStudent(id int, label string) *Student {
	return &Student{ID: id, Label: label}
}

func (r *Student) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("student: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("student %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("student %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("student %d: negative price", r.ID)
	}
	return nil
}

func (r *Student) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Student) Describe() string {
	return fmt.Sprintf("student #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortStudentsByLabel(rs []*Student) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterStudentsByTag(rs []*Student, tag string) []*Student {
	var out []*Student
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

// Grade models a grade record kept by the back office.
type Grade struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewGrade(id int, label string) *Grade {
	return &Grade{ID: id, Label: label}
}

func (r *Grade) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("grade: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("grade %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("grade %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("grade %d: negative price", r.ID)
	}
	return nil
}

func (r *Grade) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Grade) Describe() string {
	return fmt.Sprintf("grade #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortGradesByLabel(rs []*Grade) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterGradesByTag(rs []*Grade, tag string) []*Grade {
	var out []*Grade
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

// Exam models a exam record kept by the back office.
type Exam struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewExam(id int, label string) *Exam {
	return &Exam{ID: id, Label: label}
}

func (r *Exam) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("exam: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("exam %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("exam %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("exam %d: negative price", r.ID)
	}
	return nil
}

func (r *Exam) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Exam) Describe() string {
	return fmt.Sprintf("exam #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortExamsByLabel(rs []*Exam) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterExamsByTag(rs []*Exam, tag string) []*Exam {
	var out []*Exam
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

// Patient models a patient record kept by the back office.
type Patient struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewPatient(id int, label string) *Patient {
	return &Patient{ID: id, Label: label}
}

func (r *Patient) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("patient: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("patient %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("patient %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("patient %d: negative price", r.ID)
	}
	return nil
}

func (r *Patient) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Patient) Describe() string {
	return fmt.Sprintf("patient #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortPatientsByLabel(rs []*Patient) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterPatientsByTag(rs []*Patient, tag string) []*Patient {
	var out []*Patient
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

// Visit models a visit record kept by the back office.
type Visit struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewVisit(id int, label string) *Visit {
	return &Visit{ID: id, Label: label}
}

func (r *Visit) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("visit: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("visit %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("visit %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("visit %d: negative price", r.ID)
	}
	return nil
}

func (r *Visit) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Visit) Describe() string {
	return fmt.Sprintf("visit #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortVisitsByLabel(rs []*Visit) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterVisitsByTag(rs []*Visit, tag string) []*Visit {
	var out []*Visit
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

// Prescription models a prescription record kept by the back office.
type Prescription struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewPrescription(id int, label string) *Prescription {
	return &Prescription{ID: id, Label: label}
}

func (r *Prescription) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("prescription: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("prescription %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("prescription %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("prescription %d: negative price", r.ID)
	}
	return nil
}

func (r *Prescription) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Prescription) Describe() string {
	return fmt.Sprintf("prescription #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortPrescriptionsByLabel(rs []*Prescription) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterPrescriptionsByTag(rs []*Prescription, tag string) []*Prescription {
	var out []*Prescription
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

// Clinic models a clinic record kept by the back office.
type Clinic struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewClinic(id int, label string) *Clinic {
	return &Clinic{ID: id, Label: label}
}

func (r *Clinic) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("clinic: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("clinic %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("clinic %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("clinic %d: negative price", r.ID)
	}
	return nil
}

func (r *Clinic) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Clinic) Describe() string {
	return fmt.Sprintf("clinic #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortClinicsByLabel(rs []*Clinic) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterClinicsByTag(rs []*Clinic, tag string) []*Clinic {
	var out []*Clinic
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

// Vehicle models a vehicle record kept by the back office.
type Vehicle struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewVehicle(id int, label string) *Vehicle {
	return &Vehicle{ID: id, Label: label}
}

func (r *Vehicle) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("vehicle: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("vehicle %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("vehicle %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("vehicle %d: negative price", r.ID)
	}
	return nil
}

func (r *Vehicle) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Vehicle) Describe() string {
	return fmt.Sprintf("vehicle #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortVehiclesByLabel(rs []*Vehicle) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterVehiclesByTag(rs []*Vehicle, tag string) []*Vehicle {
	var out []*Vehicle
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

// Route models a route record kept by the back office.
type Route struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewRoute(id int, label string) *Route {
	return &Route{ID: id, Label: label}
}

func (r *Route) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("route: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("route %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("route %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("route %d: negative price", r.ID)
	}
	return nil
}

func (r *Route) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Route) Describe() string {
	return fmt.Sprintf("route #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortRoutesByLabel(rs []*Route) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterRoutesByTag(rs []*Route, tag string) []*Route {
	var out []*Route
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

// Driver models a driver record kept by the back office.
type Driver struct {
	ID       int
	Label    string
	Quantity int
	Price    float64
	Tags     []string
}

func NewDriver(id int, label string) *Driver {
	return &Driver{ID: id, Label: label}
}

func (r *Driver) Validate() error {
	if r.ID <= 0 {
		return fmt.Errorf("driver: invalid id %d", r.ID)
	}
	if strings.TrimSpace(r.Label) == "" {
		return fmt.Errorf("driver %d: empty label", r.ID)
	}
	if r.Quantity < 0 {
		return fmt.Errorf("driver %d: negative quantity", r.ID)
	}
	if r.Price < 0 {
		return fmt.Errorf("driver %d: negative price", r.ID)
	}
	return nil
}

func (r *Driver) Total() float64 { return float64(r.Quantity) * r.Price }

func (r *Driver) Describe() string {
	return fmt.Sprintf("driver #%d %q x%d @ %.2f", r.ID, r.Label, r.Quantity, r.Price)
}

func SortDriversByLabel(rs []*Driver) {
	sort.Slice(rs, func(i, j int) bool { return rs[i].Label < rs[j].Label })
}

func FilterDriversByTag(rs []*Driver, tag string) []*Driver {
	var out []*Driver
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
