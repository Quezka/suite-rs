//! sample diagrams (`ligature --demo`), built through the use cases like a user (= python `demo.py`)

use crate::application::editor::Editor;
use crate::application::errors::AppResult;
use crate::application::inputs::{AttributeInput as A, ClassInput, EntityInput, GeneralisationInput, LinkInput, ParticipantInput as P,
                                 RelationshipInput};
use crate::application::types::{ClassKind, DiagramKind, LinkKind, Mapping};

fn entity(name: &str, attributes: Vec<A>) -> EntityInput {
    EntityInput { name: name.into(), attributes, ..Default::default() }
}

fn rel(name: &str, participants: Vec<P>, attributes: Vec<A>) -> RelationshipInput {
    RelationshipInput { name: name.into(), participants, attributes, ..Default::default() }
}

fn class(name: &str, kind: ClassKind, attributes: &str, operations: &str) -> ClassInput {
    ClassInput { name: name.into(), kind, attributes: attributes.into(), operations: operations.into(), notes: String::new() }
}

/// students, classes, subjects, teachers: classic register exercise
pub fn school_er(e: &mut Editor) -> AppResult {
    e.new_diagram(DiagramKind::Er, "Registro scolastico");
    let classe = e.add_entity(100.0, 140.0, "Classe");
    let studente = e.add_entity(760.0, 140.0, "Studente");
    let materia = e.add_entity(760.0, 540.0, "Materia");
    let docente = e.add_entity(100.0, 540.0, "Docente");
    e.update_entity(&classe, &entity("Classe", vec![A::typed("id_classe", "INT").key(), A::typed("anno", "INT"), A::typed("sezione", "CHAR(1)")]))?;
    e.update_entity(&studente, &entity("Studente", vec![A::typed("matricola", "CHAR(8)").key(), A::new("nome"), A::new("cognome"),
                                                         A::typed("data_nascita", "DATE"), A::new("email").optional()]))?;
    e.update_entity(&materia, &entity("Materia", vec![A::typed("codice", "CHAR(5)").key(), A::new("nome")]))?;
    e.update_entity(&docente, &entity("Docente", vec![A::typed("cf", "CHAR(16)").key(), A::new("nome"), A::new("cognome")]))?;
    let frequenta = e.add_relationship(&[studente.clone(), classe.clone()], "Frequenta", None)?;
    e.update_relationship(&frequenta, &rel("Frequenta", vec![P::new(&studente, "(1,1)"), P::new(&classe, "(1,N)")], vec![]))?;
    let voto = e.add_relationship(&[studente.clone(), materia.clone()], "Valutazione", None)?;
    e.update_relationship(&voto, &rel("Valutazione", vec![P::new(&studente, "(0,N)"), P::new(&materia, "(0,N)")],
                                      vec![A::typed("voto", "DECIMAL(4,2)"), A::typed("data", "DATE")]))?;
    let insegna = e.add_relationship(&[docente.clone(), materia.clone()], "Insegna", None)?;
    e.update_relationship(&insegna, &rel("Insegna", vec![P::new(&docente, "(1,N)"), P::new(&materia, "(1,N)")], vec![]))?;
    let coordina = e.add_relationship(&[docente.clone(), classe.clone()], "Coordina", None)?;
    e.update_relationship(&coordina, &rel("Coordina", vec![P::new(&docente, "(0,1)"), P::new(&classe, "(1,1)")], vec![]))?;
    e.settle();
    Ok(())
}

/// people = students | teachers (generalisation), courses, exams
pub fn university_er(e: &mut Editor) -> AppResult {
    e.new_diagram(DiagramKind::Er, "Università");
    let persona = e.add_entity(400.0, 100.0, "Persona");
    let studente = e.add_entity(200.0, 330.0, "Studente");
    let docente = e.add_entity(600.0, 330.0, "Docente");
    let corso = e.add_entity(400.0, 580.0, "Corso");
    e.update_entity(&persona, &entity("Persona", vec![A::typed("cf", "CHAR(16)").key(), A::new("nome"), A::new("cognome"), A::new("email").optional()]))?;
    e.update_entity(&studente, &entity("Studente", vec![A::typed("matricola", "CHAR(8)"), A::typed("anno_corso", "INT")]))?;
    e.update_entity(&docente, &entity("Docente", vec![A::new("ruolo")]))?;
    e.update_entity(&corso, &entity("Corso", vec![A::typed("codice", "CHAR(6)").key(), A::new("titolo"), A::typed("cfu", "INT")]))?;
    let g = e.add_generalisation(&studente, &persona)?;
    e.add_generalisation(&docente, &persona)?;
    e.update_generalisation(&g, &GeneralisationInput { children: vec![studente.clone(), docente.clone()], total: false, exclusive: true,
                                                       mapping: Mapping::Separate })?;
    let esame = e.add_relationship(&[studente.clone(), corso.clone()], "Esame", None)?;
    e.update_relationship(&esame, &rel("Esame", vec![P::new(&studente, "(0,N)"), P::new(&corso, "(0,N)")],
                                       vec![A::typed("voto", "INT"), A::typed("data", "DATE")]))?;
    let tiene = e.add_relationship(&[docente.clone(), corso.clone()], "Tiene", None)?;
    e.update_relationship(&tiene, &rel("Tiene", vec![P::new(&docente, "(0,N)"), P::new(&corso, "(1,1)")], vec![]))?;
    e.settle();
    Ok(())
}

/// shapes: inheritance, interface, composition
pub fn shapes_uml(e: &mut Editor) -> AppResult {
    e.new_diagram(DiagramKind::Uml, "Figure geometriche");
    let figura = e.add_class(360.0, 120.0, "Figura");
    let cerchio = e.add_class(200.0, 400.0, "Cerchio");
    let rettangolo = e.add_class(520.0, 400.0, "Rettangolo");
    let disegnabile = e.add_class(720.0, 120.0, "Disegnabile");
    let disegno = e.add_class(60.0, 120.0, "Disegno");
    e.update_class(&figura, &class("Figura", ClassKind::Abstract, "# nome: String", "+ abstract area(): double\n+ getNome(): String"))?;
    e.update_class(&cerchio, &class("Cerchio", ClassKind::Class, "- raggio: double", "+ Cerchio(raggio: double)\n+ area(): double"))?;
    e.update_class(&rettangolo, &class("Rettangolo", ClassKind::Class, "- base: double\n- altezza: double", "+ area(): double"))?;
    e.update_class(&disegnabile, &class("Disegnabile", ClassKind::Interface, "", "+ disegna(): void"))?;
    e.update_class(&disegno, &class("Disegno", ClassKind::Class, "- titolo: String\n+ static conteggio: int", "+ aggiungi(f: Figura): void"))?;
    e.add_link(LinkKind::Inheritance, &cerchio, &figura)?;
    e.add_link(LinkKind::Inheritance, &rettangolo, &figura)?;
    e.add_link(LinkKind::Realization, &figura, &disegnabile)?;
    let composition = e.add_link(LinkKind::Composition, &disegno, &figura)?;
    e.update_link(&composition, &LinkInput { kind: LinkKind::Composition, source_multiplicity: "1".into(), target_multiplicity: "0..*".into(),
                                             label: "contiene".into() })?;
    e.settle();
    Ok(())
}
