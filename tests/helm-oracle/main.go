// Command helm-oracle records what the pinned Helm version renders from local charts.
// Run go run . from tests/helm-oracle. The normal Rust suite reads the recording offline.
package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"

	"gopkg.in/yaml.v3"
)

type record struct {
	Fixture string      `json:"fixture"`
	Chart   string      `json:"chart"`
	Values  string      `json:"values"`
	Images  []string    `json:"images"`
	Hosts   []string    `json:"hosts"`
	Env     [][2]string `json:"env"`
}

type container struct {
	Image string
	Env   []struct {
		Name  string
		Value *string
	}
}
type pod struct {
	Containers []container
	Init       []container `yaml:"initContainers"`
}
type template struct{ Spec pod }
type object struct {
	Kind string
	Spec struct {
		Template  template
		Job       struct{ Spec struct{ Template template } } `yaml:"jobTemplate"`
		Rules     []struct{ Host string }
		Hostnames []string
	}
}

func collect(render []byte, r *record) error {
	docs := yaml.NewDecoder(bytes.NewReader(render))
	for {
		var obj object
		err := docs.Decode(&obj)
		if err == io.EOF {
			break
		}
		if err != nil {
			return err
		}
		p := obj.Spec.Template.Spec
		switch obj.Kind {
		case "Deployment", "DaemonSet", "StatefulSet", "Job":
		case "CronJob":
			p = obj.Spec.Job.Spec.Template.Spec
		case "Ingress":
			for _, rule := range obj.Spec.Rules {
				if rule.Host != "" {
					r.Hosts = append(r.Hosts, rule.Host)
				}
			}
			continue
		case "HTTPRoute":
			r.Hosts = append(r.Hosts, obj.Spec.Hostnames...)
			continue
		default:
			continue
		}
		for _, c := range append(p.Containers, p.Init...) {
			if c.Image != "" {
				r.Images = append(r.Images, c.Image)
			}
			for _, e := range c.Env {
				if e.Name != "" && e.Value != nil {
					r.Env = append(r.Env, [2]string{e.Name, *e.Value})
				}
			}
		}
	}
	slices.Sort(r.Images)
	r.Images = slices.Compact(r.Images)
	slices.Sort(r.Hosts)
	r.Hosts = slices.Compact(r.Hosts)
	slices.SortFunc(r.Env, func(a, b [2]string) int {
		if cmp := strings.Compare(a[0], b[0]); cmp != 0 {
			return cmp
		}
		return strings.Compare(a[1], b[1])
	})
	r.Env = slices.Compact(r.Env)
	return nil
}

func run() error {
	home, err := os.MkdirTemp("", "helm-oracle-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(home)
	helm := func(args ...string) ([]byte, error) {
		cmd := exec.Command("helm", args...)
		cmd.Env = append(os.Environ(), "HELM_CACHE_HOME="+home+"/cache", "HELM_CONFIG_HOME="+home+"/config", "HELM_DATA_HOME="+home+"/data")
		cmd.Stderr = os.Stderr
		return cmd.Output()
	}
	ver, err := helm("version", "--template", "{{.Version}}")
	if err != nil {
		return err
	}
	if string(ver) != "v3.19.0" {
		return fmt.Errorf("expected Helm v3.19.0, got %s", ver)
	}
	cases, err := os.Open("cases.tsv")
	if err != nil {
		return err
	}
	defer cases.Close()
	var result bytes.Buffer
	enc := json.NewEncoder(&result)
	enc.SetEscapeHTML(false)
	scanner := bufio.NewScanner(cases)
	for scanner.Scan() {
		line := scanner.Text()
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		row := strings.Split(line, "\t")
		if len(row) != 3 {
			return fmt.Errorf("invalid chart case %q", line)
		}
		for _, env := range strings.Split(row[2], ",") {
			chart := filepath.Join("../fixtures", row[0], row[1])
			args := []string{"template", "oracle", chart}
			file := "values.yaml"
			if env != "base" {
				file = "values-" + env + ".yaml"
				args = append(args, "-f", filepath.Join(chart, file))
			}
			output, err := helm(args...)
			if err != nil {
				return fmt.Errorf("%s %s: %w", chart, env, err)
			}
			r := record{row[0], row[1], file, []string{}, []string{}, [][2]string{}}
			if err := collect(output, &r); err != nil {
				return err
			}
			if err := enc.Encode(r); err != nil {
				return err
			}
		}
	}
	if err := scanner.Err(); err != nil {
		return err
	}
	return os.WriteFile("recorded.jsonl", result.Bytes(), 0644)
}
func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
