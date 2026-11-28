use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::PinKind;

enum Visit<'a> {
    Enter {
        path: Vec<String>,
        sheet_id: &'a str,
    },
    Leave(&'a str),
}

pub(super) fn flatten<'a>(design: &'a Design, root: &str) -> Result<FlatNetlist<'a>, NetlistError> {
    let mut components = BTreeMap::new();
    let mut graph = Graph::default();
    let mut active = BTreeSet::new();
    let mut pending = vec![Visit::Enter {
        path: Vec::new(),
        sheet_id: root,
    }];
    while let Some(visit) = pending.pop() {
        let (path, sheet_id) = match visit {
            Visit::Enter { path, sheet_id } => (path, sheet_id),
            Visit::Leave(sheet_id) => {
                active.remove(sheet_id);
                continue;
            }
        };
        let sheet = find_sheet(design, &path, sheet_id)?;
        if !active.insert(sheet_id) {
            return Err(error(&path, ErrorKind::RecursiveSheet(sheet_id.into())));
        }
        for (kind, has_blank) in [
            ("junction", has_blank(sheet.junctions.iter())),
            ("port", has_blank(sheet.ports.iter())),
            ("instance", has_blank(sheet.instances.keys())),
            ("net", has_blank(sheet.nets.keys())),
        ] {
            if has_blank {
                return Err(error(&path, ErrorKind::BlankId(kind)));
            }
        }
        let pins = pin_index(sheet, &path, &mut components)?;
        let mut children = BTreeMap::new();
        pending.push(Visit::Leave(sheet_id));
        for (instance, child_id) in sheet.instances.iter().rev() {
            let child_path = child_path(&path, instance);
            children.insert(instance, find_sheet(design, &child_path, child_id)?);
            pending.push(Visit::Enter {
                path: child_path,
                sheet_id: child_id,
            });
        }
        let node = |graph: &mut Graph, endpoint: &Endpoint| {
            resolve(endpoint, &path, sheet, &children, &pins)
                .map(|(node, power)| graph.node(node, power))
                .map_err(|problem| {
                    error(
                        &path,
                        ErrorKind::InvalidEndpoint {
                            endpoint: endpoint.clone(),
                            problem,
                        },
                    )
                })
        };
        for Wire(a, b) in &sheet.wires {
            let a = node(&mut graph, a)?;
            let b = node(&mut graph, b)?;
            graph.join(a, b);
        }
        for (id, declaration) in &sheet.nets {
            if let Some(NetClass::Custom(class)) = &declaration.class {
                if class.trim().is_empty() || !design.custom_classes.contains(class) {
                    return Err(error(
                        &path,
                        ErrorKind::UnknownClass {
                            net: id.clone(),
                            class: class.clone(),
                        },
                    ));
                }
            }
            let Some((first, rest)) = declaration.endpoints.split_first() else {
                return Err(error(&path, ErrorKind::EmptyNet(id.clone())));
            };
            let first = node(&mut graph, first)?;
            for endpoint in rest {
                let member = node(&mut graph, endpoint)?;
                graph.join(first, member);
            }
            if declaration.ground {
                if let Some(ground) = graph.ground {
                    graph.join(first, ground);
                } else {
                    graph.ground = Some(first);
                }
            }
            graph.declarations.insert(
                Scoped {
                    path: path.clone(),
                    local: id.clone(),
                },
                (first, declaration),
            );
        }
    }
    graph.finish(components)
}

fn error(path: &[String], kind: ErrorKind) -> NetlistError {
    NetlistError {
        path: path.to_vec(),
        kind,
    }
}

fn has_blank<'a>(mut keys: impl Iterator<Item = &'a String>) -> bool {
    keys.any(|id| id.trim().is_empty())
}

fn find_sheet<'a>(
    design: &'a Design,
    path: &[String],
    sheet_id: &str,
) -> Result<&'a Sheet, NetlistError> {
    if sheet_id.trim().is_empty() {
        return Err(error(path, ErrorKind::BlankId("sheet")));
    }
    design
        .sheets
        .get(sheet_id)
        .ok_or_else(|| error(path, ErrorKind::UnknownSheet(sheet_id.into())))
}

fn child_path(path: &[String], instance: &str) -> Vec<String> {
    let mut result = path.to_vec();
    result.push(instance.into());
    result
}

type PinIndex<'a> = BTreeMap<&'a ComponentId, BTreeMap<&'a PinId, PinKind>>;

fn pin_index<'a>(
    sheet: &'a Sheet,
    path: &[String],
    components: &mut BTreeMap<ComponentRef, &'a Component>,
) -> Result<PinIndex<'a>, NetlistError> {
    let mut result = BTreeMap::new();
    for component in &sheet.model.components {
        let id = &component.id;
        if id.as_str().trim().is_empty() {
            return Err(error(path, ErrorKind::BlankId("component")));
        }
        if result.contains_key(id) {
            return Err(error(path, ErrorKind::DuplicateComponent(id.clone())));
        }
        let mut pins = BTreeMap::new();
        for pin in &component.pins {
            if pin.id.as_str().is_empty()
                || pin.id.as_str().chars().any(char::is_whitespace)
                || pins.insert(&pin.id, pin.kind).is_some()
            {
                return Err(error(
                    path,
                    ErrorKind::InvalidPinId {
                        component: id.clone(),
                        pin: pin.id.clone(),
                    },
                ));
            }
        }
        result.insert(id, pins);
        components.insert(
            Scoped {
                path: path.to_vec(),
                local: id.clone(),
            },
            component,
        );
    }
    Ok(result)
}

fn resolve(
    endpoint: &Endpoint,
    path: &[String],
    sheet: &Sheet,
    children: &BTreeMap<&String, &Sheet>,
    pins: &PinIndex<'_>,
) -> Result<(Node, bool), EndpointProblem> {
    use EndpointProblem::*;

    let terminal = match endpoint {
        Endpoint::Local(terminal) => terminal,
        Endpoint::ChildPort { instance, port } => {
            let child = children.get(instance).ok_or(UnknownInstance)?;
            if !child.ports.contains(port) {
                return Err(UnknownChildPort);
            }
            return Ok((
                Scoped {
                    path: child_path(path, instance),
                    local: Terminal::Port(port.clone()),
                },
                false,
            ));
        }
    };
    let power = match terminal {
        Terminal::Pin { component, pin } => match pins
            .get(component)
            .ok_or(UnknownComponent)?
            .get(pin)
            .ok_or(UnknownPin)?
        {
            PinKind::NoConnect => return Err(NoConnectPin),
            PinKind::PowerIn | PinKind::PowerOut => true,
            _ => false,
        },
        Terminal::Junction(id) if !sheet.junctions.contains(id) => return Err(UnknownJunction),
        Terminal::Port(id) if !sheet.ports.contains(id) => return Err(UnknownPort),
        _ => false,
    };
    Ok((
        Scoped {
            path: path.to_vec(),
            local: terminal.clone(),
        },
        power,
    ))
}

#[derive(Default)]
struct Graph<'a> {
    nodes: BTreeMap<Node, (usize, bool)>,
    sets: DisjointSets,
    ground: Option<usize>,
    declarations: BTreeMap<NetRef, (usize, &'a NetDeclaration)>,
}

#[derive(Default)]
struct Group {
    nodes: BTreeSet<Node>,
    power: bool,
    class: Option<NetClass>,
    declarations: BTreeMap<NetRef, Option<String>>,
}

impl<'a> Graph<'a> {
    fn node(&mut self, node: Node, power: bool) -> usize {
        self.nodes
            .entry(node)
            .or_insert_with(|| (self.sets.insert(), power))
            .0
    }

    fn join(&mut self, a: usize, b: usize) {
        self.sets.join(a, b);
    }

    fn finish(
        mut self,
        components: BTreeMap<ComponentRef, &'a Component>,
    ) -> Result<FlatNetlist<'a>, NetlistError> {
        let ground = self.ground.map(|index| self.sets.root(index));
        let mut groups = BTreeMap::<usize, Group>::new();
        for (node, (index, power)) in self.nodes {
            let group = groups.entry(self.sets.root(index)).or_default();
            group.nodes.insert(node);
            group.power |= power;
        }
        for (id, (index, declaration)) in self.declarations {
            let group = groups
                .get_mut(&self.sets.root(index))
                .expect("group exists");
            if let Some(second) = &declaration.class {
                if let Some(first) = &group.class {
                    if first != second {
                        return Err(error(
                            &id.path,
                            ErrorKind::ConflictingClasses {
                                net: id.local,
                                first: first.clone(),
                                second: second.clone(),
                            },
                        ));
                    }
                } else {
                    group.class = Some(second.clone());
                }
            }
            group.declarations.insert(id, declaration.name.clone());
        }

        let mut flat = FlatNetlist {
            components,
            nets: BTreeMap::new(),
            node_nets: BTreeMap::new(),
        };
        for (index, group) in groups {
            let grounded = Some(index) == ground;
            let id = if grounded {
                NetId::Ground
            } else if let Some(id) = group.declarations.keys().next() {
                NetId::Explicit(id.clone())
            } else {
                NetId::Implicit(group.nodes.first().expect("group is nonempty").clone())
            };
            let name = if grounded {
                Some("0".into())
            } else {
                group
                    .declarations
                    .values()
                    .find_map(Option::as_ref)
                    .cloned()
            };
            let class = group.class.unwrap_or(if grounded || group.power {
                NetClass::Power
            } else {
                NetClass::Signal
            });
            for node in &group.nodes {
                flat.node_nets.insert(node.clone(), id.clone());
            }
            flat.nets.insert(
                id,
                Net {
                    name,
                    class,
                    nodes: group.nodes,
                    declarations: group.declarations,
                },
            );
        }
        Ok(flat)
    }
}

#[derive(Default)]
struct DisjointSets {
    parents: Vec<usize>,
    sizes: Vec<usize>,
}

impl DisjointSets {
    fn insert(&mut self) -> usize {
        let index = self.parents.len();
        self.parents.push(index);
        self.sizes.push(1);
        index
    }

    fn root(&mut self, mut index: usize) -> usize {
        while self.parents[index] != index {
            self.parents[index] = self.parents[self.parents[index]];
            index = self.parents[index];
        }
        index
    }

    fn join(&mut self, a: usize, b: usize) {
        let (mut a, mut b) = (self.root(a), self.root(b));
        if a == b {
            return;
        }
        if self.sizes[a] < self.sizes[b] {
            std::mem::swap(&mut a, &mut b);
        }
        self.parents[b] = a;
        self.sizes[a] += self.sizes[b];
    }
}
