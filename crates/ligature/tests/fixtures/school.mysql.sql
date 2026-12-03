CREATE TABLE Materia (
    codice CHAR(5) NOT NULL,
    nome VARCHAR(50) NOT NULL,
    PRIMARY KEY (codice)
) ENGINE=InnoDB;

CREATE TABLE Docente (
    cf CHAR(16) NOT NULL,
    nome VARCHAR(50) NOT NULL,
    cognome VARCHAR(50) NOT NULL,
    PRIMARY KEY (cf)
) ENGINE=InnoDB;

CREATE TABLE Classe (
    id_classe INT NOT NULL,
    anno INT NOT NULL,
    sezione CHAR(1) NOT NULL,
    cf_docente CHAR(16) NOT NULL,
    PRIMARY KEY (id_classe),
    UNIQUE (cf_docente),
    FOREIGN KEY (cf_docente) REFERENCES Docente (cf)
) ENGINE=InnoDB;

CREATE TABLE Insegna (
    cf_docente CHAR(16) NOT NULL,
    codice_materia CHAR(5) NOT NULL,
    PRIMARY KEY (cf_docente, codice_materia),
    FOREIGN KEY (cf_docente) REFERENCES Docente (cf),
    FOREIGN KEY (codice_materia) REFERENCES Materia (codice)
) ENGINE=InnoDB;

CREATE TABLE Studente (
    matricola CHAR(8) NOT NULL,
    nome VARCHAR(50) NOT NULL,
    cognome VARCHAR(50) NOT NULL,
    data_nascita DATE NOT NULL,
    email VARCHAR(50),
    id_classe INT NOT NULL,
    PRIMARY KEY (matricola),
    FOREIGN KEY (id_classe) REFERENCES Classe (id_classe)
) ENGINE=InnoDB;

CREATE TABLE Valutazione (
    matricola_studente CHAR(8) NOT NULL,
    codice_materia CHAR(5) NOT NULL,
    voto DECIMAL(4,2) NOT NULL,
    data DATE NOT NULL,
    PRIMARY KEY (matricola_studente, codice_materia),
    FOREIGN KEY (matricola_studente) REFERENCES Studente (matricola),
    FOREIGN KEY (codice_materia) REFERENCES Materia (codice)
) ENGINE=InnoDB;
