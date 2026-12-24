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
